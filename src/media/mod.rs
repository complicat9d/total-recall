mod ffmpeg;
mod mime;

use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, ensure};
use gemini_rust::{ClientError, Gemini, InteractionStatus};
use serde_json::{Value, json};

use crate::{config::LLMConfig, models::message::MediaDescription, storage::Permit};

const RETRY_DELAYS_SECS: [u64; 4] = [2, 4, 8, 16];

fn retry_delay_ms(base_secs: u64) -> u64 {
    let base_ms = base_secs * 1_000;
    let jitter = base_ms / 5;
    let min_ms = (base_ms - jitter).max(2_000);
    let max_ms = (base_ms + jitter).min(16_000);
    fastrand::u64(min_ms..=max_ms)
}

fn response_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["summary", "speech", "visible_text", "details", "entities"],
        "properties": {
            "summary": {
                "type": "string",
                "description": "One short factual sentence describing the main subject and action."
            },
            "speech": {
                "type": ["string", "null"],
                "description": "Quote clearly audible spoken dialogue, including brief reactions and shouts, in the original language. Exclude singing. Use null if absent."
            },
            "visible_text": {
                "type": ["string", "null"],
                "description": "Copy distinct text actually visible in the image or frames, such as signs, titles or errors. Exclude audio, subtitles and lyrics. Use null if absent."
            },
            "details": {
                "type": ["string", "null"],
                "description": "Brief distinctive context beyond the summary. Use null if absent."
            },
            "entities": {
                "type": "array",
                "maxItems": 10,
                "items": {"type": "string"},
                "description": "Unique, confidently identified names, places, products or works. Use [] if absent."
            }
        }
    })
}

fn parse_description(text: &str) -> Result<MediaDescription> {
    let value: Value = serde_json::from_str(text).map_err(|_| anyhow!("invalid JSON"))?;
    let fields = value
        .as_object()
        .ok_or_else(|| anyhow!("expected object"))?;
    let required = ["summary", "speech", "visible_text", "details", "entities"];
    ensure!(
        fields.len() == required.len() && required.iter().all(|key| fields.contains_key(*key)),
        "unexpected or missing fields"
    );

    let mut media: MediaDescription =
        serde_json::from_value(value).map_err(|_| anyhow!("invalid field types"))?;

    let summary = media.summary.as_deref().unwrap_or_default().trim();
    ensure!(!summary.is_empty(), "empty summary");
    ensure!(summary.chars().count() <= 200, "summary too long");
    media.summary = Some(summary.to_owned());

    for (name, field, limit) in [
        ("details", &mut media.details, 500),
        ("visible_text", &mut media.visible_text, 800),
        ("speech", &mut media.speech, 1000),
    ] {
        if let Some(raw) = field.take() {
            let trimmed = raw.trim();
            ensure!(trimmed.chars().count() <= limit, "{name} too long");
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("none") {
                *field = Some(trimmed.to_owned());
            }
        }
    }

    ensure!(media.entities.len() <= 10, "too many entities");
    for entity in &mut media.entities {
        let trimmed = entity.trim();
        ensure!(!trimmed.is_empty(), "empty entity");
        ensure!(trimmed.chars().count() <= 100, "entity too long");
        *entity = trimmed.to_owned();
    }
    Ok(media)
}

pub struct Transcriber {
    client: Gemini,
    model: String,
    prompt: String,
    max_output_tokens: i64,
}

impl Transcriber {
    pub fn new(config: LLMConfig) -> Result<Self> {
        Ok(Self {
            client: Gemini::new(&config.api_key)?,
            model: config.model,
            prompt: config.prompt,
            max_output_tokens: config.max_output_tokens,
        })
    }

    pub async fn transcribe(&self, buffer: &[u8], permit: &Permit) -> Result<MediaDescription> {
        let started = Instant::now();
        ensure!(permit.valid(), "Transcription consent revoked");
        let content = mime::get_content(buffer).await?;
        let request = self
            .client
            .create_interaction()
            .with_model(&self.model)
            .with_system_instruction(&self.prompt)
            .with_max_output_tokens(self.max_output_tokens)
            .with_json_schema(response_schema())
            .with_content_input(vec![content]);

        let mut delays = RETRY_DELAYS_SECS.into_iter();
        loop {
            ensure!(permit.valid(), "Transcription consent revoked");
            let attempt = RETRY_DELAYS_SECS.len() + 1 - delays.len();
            let sent = Instant::now();
            let reason = match request.clone().execute().await {
                Ok(response) => {
                    ensure!(permit.valid(), "Transcription consent revoked");
                    let usage = response.usage.as_ref();
                    tracing::debug!(
                        attempt,
                        model = %self.model,
                        status = ?response.status,
                        max_output_tokens = self.max_output_tokens,
                        input_tokens = ?usage.and_then(|u| u.total_input_tokens),
                        output_tokens = ?usage.and_then(|u| u.total_output_tokens),
                        thought_tokens = ?usage.and_then(|u| u.total_thought_tokens),
                        elapsed_ms = sent.elapsed().as_millis() as u64,
                        "Gemini response"
                    );

                    let error = if response.is_completed() {
                        match parse_description(&response.output_text()) {
                            Ok(media) => {
                                tracing::debug!(
                                    attempt,
                                    has_speech = media.speech.is_some(),
                                    has_ocr = media.visible_text.is_some(),
                                    elapsed_ms = started.elapsed().as_millis() as u64,
                                    "Transcription completed"
                                );
                                return Ok(media);
                            }
                            Err(err) => err,
                        }
                    } else {
                        ensure!(
                            response.status == InteractionStatus::Incomplete,
                            "Gemini interaction ended with status {:?}",
                            response.status
                        );
                        anyhow!("incomplete response")
                    };

                    error.to_string()
                }
                Err(err) => match err {
                    ClientError::BadResponse {
                        code: code @ (408 | 429 | 500 | 502..=504),
                        ..
                    } => format!("HTTP {code}"),
                    ClientError::BadResponse { code, .. } => {
                        return Err(anyhow!("Gemini HTTP {code}"));
                    }
                    ClientError::PerformRequestNew { source } if source.is_timeout() => {
                        "request timeout".to_owned()
                    }
                    ClientError::PerformRequestNew { .. } | ClientError::PerformRequest { .. } => {
                        "transport failure".to_owned()
                    }
                    ClientError::Deserialize { .. } | ClientError::DecodeResponse { .. } => {
                        "invalid API response".to_owned()
                    }
                    _ => return Err(anyhow!("Gemini request failed")),
                },
            };
            let Some(base_secs) = delays.next() else {
                tracing::warn!(attempt, %reason, "Gemini retries exhausted");
                return Err(anyhow!("Gemini failed after {attempt} attempts: {reason}"));
            };
            let delay_ms = retry_delay_ms(base_secs);
            tracing::warn!(attempt, %reason, delay_ms, "Retrying Gemini request");
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
    }
}
