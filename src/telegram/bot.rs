use std::sync::Arc;

use teloxide::{dispatching::UpdateHandler, dptree, prelude::*};

use crate::{config::TLConfig, state::BotState};

use super::handlers::{inline::handle_inline, message::handle_message};

fn schema() -> UpdateHandler<anyhow::Error> {
    dptree::entry()
        .branch(Update::filter_message().endpoint(handle_message))
        .branch(Update::filter_edited_message().endpoint(handle_message))
        .branch(Update::filter_inline_query().endpoint(handle_inline))
}

pub async fn run(config: &TLConfig, state: Arc<BotState>) -> anyhow::Result<()> {
    let bot = Bot::new(config.token.clone());

    bot.get_me().await?;

    Dispatcher::builder(bot, schema())
        .dependencies(dptree::deps![state])
        .enable_ctrlc_handler()
        .build()
        .dispatch()
        .await;

    Ok(())
}
