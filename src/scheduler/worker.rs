use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use futures::StreamExt;
use teloxide::{net::Download, prelude::*, types::FileId};
use tokio::time::timeout;
use tracing::{debug, error, info, instrument, trace, warn};

use crate::{
    models::message::Message as StoredMessage,
    state::{SchedulerState, WorkerPayload},
    storage::base::VectorStoreModel,
};

const MAX_MEDIA_BYTES: usize = 20 * 1024 * 1024;

async fn download(bot: &Bot, id: &str) -> Result<Vec<u8>> {
    let started = Instant::now();
    let file = bot.get_file(FileId(id.to_owned())).await?;
    let stream = bot.download_file_stream(&file.path);
    futures::pin_mut!(stream);
    let mut buffer = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        ensure!(
            buffer.len() + chunk.len() <= MAX_MEDIA_BYTES,
            "Media exceeds limit"
        );
        buffer.extend_from_slice(&chunk);
    }
    trace!(
        bytes = buffer.len(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "Downloaded media"
    );
    Ok(buffer)
}

#[instrument(name = "index_message", level = "debug", skip_all, fields(
    message_id = message.message_id, kind = ?message.content_type,
    edited = message.updated_at.is_some()
))]
async fn process(state: &SchedulerState, mut message: StoredMessage) -> Result<()> {
    let started = Instant::now();
    let mut text = message.text.take().unwrap_or_default();
    if let (Some(transcriber), Some(id)) = (&state.transcriber, &message.file_id) {
        let media = async {
            let buffer = download(&state.bot, id)
                .await
                .context("Media download failed")?;
            transcriber
                .transcribe(&buffer)
                .await
                .context("Transcription failed")
        };
        match timeout(Duration::from_secs(90), media).await {
            Ok(Ok(transcript)) if !transcript.trim().is_empty() => {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&transcript);
            }
            Ok(Ok(_)) => debug!("Empty transcription"),
            Ok(Err(err)) => {
                warn!(stage = %err, fallback = !text.trim().is_empty(), "Media processing failed")
            }
            Err(_) => warn!("Media processing timed out"),
        }
    }
    if text.trim().is_empty() {
        if message.updated_at.is_some() {
            state
                .vector_store
                .remove(message.chat_id, message.message_id)
                .await
                .context("Qdrant delete failed")?;
        } else {
            debug!("No searchable content");
        }
        return Ok(());
    }

    let embedding = state
        .embedder
        .embed(&text)
        .await
        .context("Embedding failed")?;
    message.text = Some(text);
    let point = message
        .to_point(embedding)
        .context("Point serialization failed")?;
    state
        .vector_store
        .upsert(point)
        .await
        .context("Qdrant upsert failed")?;
    debug!(
        elapsed_ms = started.elapsed().as_millis() as u64,
        "Message indexed"
    );
    Ok(())
}

pub async fn run(mut state: SchedulerState) {
    info!("Indexing worker started");
    while let Some(task) = state.receiver.recv().await {
        let (id, result) = match task {
            WorkerPayload::Index(message) => (message.message_id, process(&state, message).await),
            WorkerPayload::Remove {
                chat_id,
                message_id,
            } => (
                message_id,
                state
                    .vector_store
                    .remove(chat_id, message_id)
                    .await
                    .context("Qdrant delete failed"),
            ),
        };
        if let Err(err) = result {
            // Display only the outer, static context. Raw upstream errors may contain secrets.
            error!(message_id = id, stage = %err, "Indexing failed");
        }
    }
    info!("Indexing worker stopped");
}
