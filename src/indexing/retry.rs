use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Timelike, Utc};
use tokio::time::sleep;
use tracing::{info, warn};

use super::IndexWorker;
use crate::storage::Consents;

pub(super) const MEDIA_ERROR: &str = "Media: ";
pub(super) const EMBEDDING_ERROR: &str = "Embedding: ";

fn until_midnight(now: DateTime<Utc>) -> Duration {
    let elapsed = Duration::new(now.num_seconds_from_midnight().into(), now.nanosecond());
    Duration::from_secs(86_400).saturating_sub(elapsed)
}

pub(super) async fn run(worker: &IndexWorker, chat_id: i64, consents: &Consents) {
    loop {
        sleep(until_midnight(Utc::now())).await;
        if let Err(err) = run_once(worker, chat_id, consents).await {
            warn!(error = %err, "Could not scan failed messages");
        }
    }
}

async fn run_once(worker: &IndexWorker, chat_id: i64, consents: &Consents) -> Result<()> {
    let mut offset = None;
    let mut attempted = 0;
    let mut skipped = 0;
    info!(chat_id, "Starting daily retry");
    loop {
        let (ids, next) = worker.messages.failed_ids(chat_id, offset).await?;
        for id in ids {
            let message = match worker.messages.failed_message(chat_id, id).await {
                Ok(Some(message)) => message,
                Ok(None) => continue,
                Err(err) => {
                    warn!(error = %err, "Failed to read retry candidate");
                    continue;
                }
            };
            let reason = message.error.as_deref().unwrap_or_default();
            let permit = if message.media.is_some() || reason.starts_with(EMBEDDING_ERROR) {
                // A failed local encoding needs no external request.
                None
            } else if message.file_id.is_some() && reason.starts_with(MEDIA_ERROR) {
                let posted = message.updated_at.unwrap_or(message.created_at);
                let Some(permit) = consents
                    .permit(message.user_id)
                    .await
                    .filter(|p| p.covers(posted))
                else {
                    skipped += 1;
                    continue;
                };
                Some(permit)
            } else {
                // Preserve unfamiliar failures rather than silently clearing them.
                warn!(
                    message_id = message.message_id,
                    "Unknown retry reason or missing file ID"
                );
                skipped += 1;
                continue;
            };
            attempted += 1;
            let message_id = message.message_id;
            if let Err(err) = worker.process(message, permit).await {
                warn!(message_id, error = %err, "Could not save retry result");
            }
        }
        let Some(next) = next else { break };
        offset = Some(next);
    }
    info!(attempted, skipped, "Daily retry finished");
    Ok(())
}
