use std::time::Instant;

use anyhow::{Context, Result, bail};
use futures::StreamExt;
use teloxide::{Bot, net::Download, requests::Requester, types::FileId};
use tokio::sync::mpsc::Receiver;
use tracing::{debug, error, info, instrument, trace, warn};

use super::IndexJob;
use crate::{
    embedding::Embedder,
    media::Transcriber,
    models::message::{MediaDescription, Message},
    storage::{Messages, Permit},
};

const MAX_MEDIA_BYTES: usize = 20 * 1024 * 1024;
const CHUNKS_PER_PASSAGE: usize = 4;

pub struct IndexWorker {
    receiver: Receiver<IndexJob>,
    messages: Messages,
    embedder: Embedder,
    transcriber: Transcriber,
    bot: Bot,
}

impl IndexWorker {
    pub fn new(
        receiver: Receiver<IndexJob>,
        messages: Messages,
        embedder: Embedder,
        transcriber: Transcriber,
        bot: Bot,
    ) -> Self {
        Self {
            receiver,
            messages,
            embedder,
            transcriber,
            bot,
        }
    }

    pub async fn run(mut self) {
        info!("Indexing worker started");
        while let Some(task) = self.receiver.recv().await {
            let (id, result) = match task {
                IndexJob::Index(message, permit) => {
                    (message.message_id, self.process(*message, permit).await)
                }
                IndexJob::Remove {
                    chat_id,
                    message_id,
                } => (
                    message_id,
                    self.messages
                        .remove(chat_id, message_id)
                        .await
                        .context("Qdrant delete failed"),
                ),
            };
            if let Err(err) = result {
                error!(message_id = id, error = %err, "Indexing failed");
            }
        }
        info!("Indexing worker stopped");
    }

    #[instrument(
        name = "index_message",
        level = "debug",
        skip_all,
        fields(
            message_id = message.message_id,
            kind = ?message.content_type,
            edited = message.updated_at.is_some(),
        )
    )]
    async fn process(&self, mut message: Message, permit: Option<Permit>) -> Result<()> {
        let started = Instant::now();

        if let (Some(id), Some(permit)) = (&message.file_id, permit) {
            let work = self.describe(id, &permit);
            match permit.until_revoked(work).await {
                Some(Ok(media)) if permit.valid() => message.media = Some(media),
                Some(Err(_)) => warn!("Media processing failed"),
                _ => debug!("Media processing cancelled after revocation"),
            }
        }

        let passages = message.passages();
        let mut vectors = Vec::new();
        for passage in &passages {
            vectors.extend(
                self.embedder
                    .encode_chunks(passage, CHUNKS_PER_PASSAGE)
                    .await?,
            );
        }
        self.messages
            .upsert(&message, vectors, passages.join("\n"))
            .await?;
        debug!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "Message indexed"
        );
        Ok(())
    }

    async fn describe(&self, id: &str, permit: &Permit) -> Result<MediaDescription> {
        let buffer = self.download(id).await.context("Media download failed")?;
        self.transcriber
            .transcribe(&buffer, permit)
            .await
            .context("Transcription failed")
    }

    async fn download(&self, id: &str) -> Result<Vec<u8>> {
        let started = Instant::now();
        let file = self.bot.get_file(FileId(id.to_owned())).await?;
        let stream = self.bot.download_file_stream(&file.path);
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
}
