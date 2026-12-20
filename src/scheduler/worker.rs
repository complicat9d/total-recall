use std::time::Instant;

use anyhow::{Context, Result, bail};
use futures::StreamExt;
use teloxide::{net::Download, prelude::*, types::FileId};
use tracing::{debug, error, info, instrument, trace, warn};

use crate::{
    models::message::Message as StoredMessage,
    state::{SchedulerState, WorkerPayload},
    storage::consents::Permit,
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
        if buffer.len() + chunk.len() > MAX_MEDIA_BYTES {
            bail!("Media exceeds limit");
        }
        buffer.extend_from_slice(&chunk);
    }
    trace!(
        bytes = buffer.len(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "Downloaded media"
    );
    Ok(buffer)
}

async fn describe(
    bot: &Bot,
    transcriber: &crate::transcription::Transcriber,
    id: &str,
    permit: &Permit,
) -> Result<crate::models::message::MediaDescription> {
    let buffer = download(bot, id).await.context("Media download failed")?;
    transcriber
        .transcribe(&buffer, permit)
        .await
        .context("Transcription failed")
}

#[instrument(name = "index_message", level = "debug", skip_all, fields(
    message_id = message.message_id, kind = ?message.content_type,
    edited = message.updated_at.is_some()
))]
async fn process(
    state: &SchedulerState,
    mut message: StoredMessage,
    permit: Option<Permit>,
) -> Result<()> {
    let started = Instant::now();

    if let (Some(id), Some(permit)) = (&message.file_id, permit) {
        let work = describe(&state.bot, &state.transcriber, id, &permit);
        match permit.until_revoked(work).await {
            Some(Ok(media)) if permit.valid() => message.media = Some(media),
            Some(Err(_)) => warn!("Media processing failed"),
            _ => debug!("Media processing cancelled after revocation"),
        }
    }
    state.vector_store.index(&state.embedder, &message).await?;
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
            WorkerPayload::Index(message, permit) => {
                (message.message_id, process(&state, *message, permit).await)
            }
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
            error!(message_id = id, stage = %err, "Indexing failed");
        }
    }
    info!("Indexing worker stopped");
}
