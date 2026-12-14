use std::sync::Arc;

use teloxide::{prelude::*, types::InlineQuery};

use crate::state::AppState;

pub async fn handle_inline(
    bot: Bot,
    query: InlineQuery,
    state: Arc<AppState>,
) -> anyhow::Result<()> {
    // Embed query.query.
    // Search Qdrant.
    // Convert results to InlineQueryResult.
    // Answer the inline query.

    Ok(())
}
