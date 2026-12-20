mod mime;

use std::time::Duration;

use anyhow::Result;
use gemini_rust::{ClientError, Gemini};
use serde_json::json;

use crate::{config::LLMConfig, models::message::MediaDescription, storage::consents::Permit};

pub struct Transcriber {
    client: Gemini,
    model: String,
    prompt: String,
}

impl Transcriber {
    pub fn new(config: LLMConfig) -> Result<Self> {
        Ok(Self {
            client: Gemini::new(&config.api_key)?,
            model: config.model,
            prompt: config.prompt,
        })
    }

    pub async fn transcribe(&self, buffer: &[u8], permit: &Permit) -> Result<MediaDescription> {
        let started = std::time::Instant::now();
        let content = mime::get_content(buffer).await?;
        let request = self
            .client
            .create_interaction()
            .with_model(&self.model)
            .with_system_instruction(&self.prompt)
            .with_json_schema(json!({
                "type":"object",
                "properties":{
                    "summary":{"type":"string"},
                    "details":{"type":"string"},
                    "visible_text":{"type":"string"},
                    "speech":{"type":"string"},
                    "entities":{"type":"array","items":{"type":"string"}}
                }
            }))
            .with_content_input(vec![content]);

        // execute consumes the builder. Reuse the prepared media on retries.
        let mut delays = [1000, 2000, 4000].into_iter();
        let response = loop {
            anyhow::ensure!(permit.valid(), "Transcription consent revoked");
            let err = match request.clone().execute().await {
                Ok(response) => break response,
                Err(err) => err,
            };
            let reason = match &err {
                ClientError::BadResponse {
                    code: code @ (408 | 429 | 500 | 502..=504),
                    ..
                } => format!("HTTP {code}"),
                ClientError::PerformRequestNew { source }
                    if source.is_request() || source.is_timeout() =>
                {
                    "transport".to_owned()
                }
                _ => return Err(err.into()),
            };
            let Some(base_ms) = delays.next() else {
                tracing::warn!(%reason, "Gemini retries exhausted");
                return Err(err.into());
            };
            let delay_ms = base_ms + fastrand::u64(0..=base_ms / 4);
            tracing::warn!(%reason, delay_ms, "Retrying Gemini request");
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        };
        let description = serde_json::from_str(&response.output_text())?;
        tracing::debug!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "Transcription completed"
        );
        Ok(description)
    }
}
