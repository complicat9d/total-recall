use std::sync::Arc;

use teloxide::{dispatching::UpdateHandler, dptree, prelude::*, utils::command::BotCommands};

use super::handlers::{
    command::{Command, handle_command},
    inline::handle_inline,
    message::handle_message,
};
use crate::state::BotState;

fn schema() -> UpdateHandler<anyhow::Error> {
    dptree::entry()
        .branch(
            Update::filter_message()
                .chain(Message::filter_text())
                .filter_command::<Command>()
                .endpoint(handle_command),
        )
        .branch(Update::filter_message().endpoint(handle_message))
        .branch(Update::filter_edited_message().endpoint(handle_message))
        .branch(Update::filter_inline_query().endpoint(handle_inline))
}

pub async fn run(bot: Bot, state: Arc<BotState>) -> anyhow::Result<()> {
    let me = bot
        .get_me()
        .await
        .map_err(|_| anyhow::anyhow!("Could not authenticate Telegram bot"))?;
    tracing::info!(
        username = me.username(),
        inline_enabled = me.supports_inline_queries,
        "Telegram bot connected"
    );

    if bot.set_my_commands(Command::bot_commands()).await.is_err() {
        tracing::warn!("Could not update the Telegram command menu");
    }

    Dispatcher::builder(bot, schema())
        .dependencies(dptree::deps![state])
        .default_handler(|_| async {})
        .error_handler(Arc::new(|err: anyhow::Error| async move {
            let category = if err.is::<teloxide::RequestError>() {
                "telegram"
            } else {
                "internal"
            };
            tracing::error!(category, "Update handler failed");
        }))
        .enable_ctrlc_handler()
        .build()
        .dispatch()
        .await;

    tracing::info!("Telegram dispatcher stopped");
    Ok(())
}
