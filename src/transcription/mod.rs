mod mime;

use crate::config::LLMConfig;
use anyhow::Result;
use gemini_rust::Gemini;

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

    pub async fn transcribe(&self, buffer: &[u8]) -> Result<String> {
        let started = std::time::Instant::now();
        let content = mime::get_content(buffer).await?;
        let response = self
            .client
            .create_interaction()
            .with_model(&self.model)
            .with_system_instruction(&self.prompt)
            .with_content_input(vec![content])
            .execute()
            .await?;
        tracing::debug!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "Transcription completed"
        );
        Ok(response.output_text())
    }
}
