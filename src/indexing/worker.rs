use std::time::Instant;

use anyhow::{Context, Result, bail};
use futures::StreamExt;
use teloxide::{Bot, net::Download, requests::Requester, types::FileId};
use tokio::sync::mpsc::Receiver;
use tracing::{debug, error, info, instrument, trace, warn};

use super::{IndexJob, retry};
use crate::{
    embedding::Embedder,
    media::Transcriber,
    models::message::{MediaDescription, Message},
    storage::{Consents, Messages, Permit},
};

const MAX_MEDIA_BYTES: usize = 20 * 1024 * 1024;
const CHUNKS_PER_PASSAGE: usize = 6;

pub struct IndexWorker {
    pub(super) messages: Messages,
    embedder: Embedder,
    transcriber: Transcriber,
    bot: Bot,
}

impl IndexWorker {
    pub fn new(messages: Messages, embedder: Embedder, transcriber: Transcriber, bot: Bot) -> Self {
        Self {
            messages,
            embedder,
            transcriber,
            bot,
        }
    }

    pub async fn run(self, receiver: Receiver<IndexJob>, chat_id: i64, consents: Consents) {
        tokio::select! {
            () = self.consume(receiver) => {},
            () = retry::run(&self, chat_id, &consents) => {},
        }
    }

    async fn consume(&self, mut receiver: Receiver<IndexJob>) {
        info!("Indexing worker started");
        while let Some(task) = receiver.recv().await {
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
    pub(super) async fn process(&self, mut message: Message, permit: Option<Permit>) -> Result<()> {
        let started = Instant::now();

        let retry = message.has_error;
        message.error = None;
        if let (Some(id), Some(permit)) = (&message.file_id, permit.as_ref()) {
            let work = self.describe(id, permit);
            match permit.until_revoked(work).await {
                Some(Ok(media)) if permit.valid() => message.media = Some(media),
                Some(Err(err)) if permit.valid() => {
                    message.error = Some(format!("{}{err}", retry::MEDIA_ERROR));
                }
                _ => debug!("Media processing cancelled after revocation"),
            }
        }

        let mut vectors = Vec::new();
        for passage in message.semantic_passages() {
            match self
                .embedder
                .encode_chunks(&passage, CHUNKS_PER_PASSAGE)
                .await
            {
                Ok(chunks) => vectors.extend(chunks),
                Err(err) => {
                    let reason = format!("{}{err}", retry::EMBEDDING_ERROR);
                    message.error = Some(match message.error.take() {
                        Some(previous) => format!("{previous}; {reason}"),
                        None => reason,
                    });
                    break;
                }
            }
        }
        if permit.as_ref().is_some_and(|p| !p.valid()) {
            if retry {
                return Ok(());
            }
            if message.media.take().is_some() {
                vectors.clear();
            }
            message.error = None;
        }

        message.has_error = message.error.is_some();
        if let Some(reason) = &message.error {
            warn!(%reason, retry, "Indexing incomplete");
        }
        self.messages
            .upsert(&message, vectors, message.passages().join("\n"), retry)
            .await?;
        debug!(
            elapsed_ms = started.elapsed().as_millis() as u64,
            "Message indexed"
        );
        Ok(())
    }

    async fn describe(&self, id: &str, permit: &Permit) -> Result<MediaDescription> {
        let buffer = self.download(id).await?;
        self.transcriber.transcribe(&buffer, permit).await
    }

    async fn download(&self, id: &str) -> Result<Vec<u8>> {
        let started = Instant::now();
        let file = self
            .bot
            .get_file(FileId(id.to_owned()))
            .await
            .map_err(|err| match err {
                teloxide::RequestError::RetryAfter(_) => {
                    anyhow::anyhow!("Telegram getFile rate limited")
                }
                teloxide::RequestError::Network(_) => {
                    anyhow::anyhow!("Telegram getFile network error")
                }
                _ => anyhow::anyhow!("Telegram getFile failed"),
            })?;
        let stream = self.bot.download_file_stream(&file.path);
        futures::pin_mut!(stream);
        let mut buffer = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("Telegram download interrupted")?;
            if buffer.len() + chunk.len() > MAX_MEDIA_BYTES {
                bail!("Telegram file exceeds 20 MiB");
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
