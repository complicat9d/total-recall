use anyhow::Result;
use gemini_rust::Gemini;
use qdrant_client::qdrant::UpsertPointsBuilder;

use crate::config::LLMConfig;
use crate::state::{SchedulerState, WorkerPayload};
use crate::storage::base::VectorStoreModel;
use crate::utils::get_content;

async fn transcribe(llm: &Gemini, config: &LLMConfig, buffer: &[u8]) -> Result<String> {
    let content = get_content(buffer).await?;

    let response = llm
        .create_interaction()
        .with_model(&config.model)
        .with_system_instruction(&config.prompt)
        .with_content_input(vec![content])
        .execute()
        .await?;

    Ok(response.output_text())
}

async fn process(
    state: &mut SchedulerState,
    config: &LLMConfig,
    task: WorkerPayload,
) -> Result<()> {
    let mut message = task.message;
    let mut text = message.text.take().unwrap_or_default();

    if let Some(buffer) = task.buffer
        && config.allow_llm_transcription
    {
        match transcribe(&state.llm, config, &buffer).await {
            Ok(transcription) if !transcription.trim().is_empty() => {
                if !text.is_empty() {
                    text.push('\n');
                }

                text.push_str(&transcription);
            }
            Ok(_) => {}
            Err(err) => {
                eprintln!("Transcription failed: {err:#}");
            }
        }
    }

    if text.trim().is_empty() {
        return Ok(());
    }

    let embedding = state.embedder.embed(&text).await?;

    message.text = Some(text);

    let point = message.to_point(embedding)?;

    state
        .vector_store
        .client
        .upsert_points(UpsertPointsBuilder::new(
            &state.vector_store.collection,
            vec![point],
        ))
        .await?;

    Ok(())
}

pub async fn run(state: &mut SchedulerState, config: &LLMConfig) {
    while let Some(task) = state.receiver.recv().await {
        if let Err(err) = process(state, config, task).await {
            eprintln!("Worker failed: {err:#}");
        }
    }
}
