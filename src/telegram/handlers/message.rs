use std::sync::Arc;
use teloxide::prelude::*;

use crate::state::AppState;

pub async fn handle_message(message: Message, state: Arc<AppState>) -> anyhow::Result<()> {
    // Convert Telegram message into your domain model.
    // Generate embedding.
    // Upsert into Qdrant.

    Ok(())
}
