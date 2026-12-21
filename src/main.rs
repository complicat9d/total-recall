mod config;
mod embedding;
mod indexing;
mod logging;
mod media;
mod models;
mod search;
mod storage;
mod telegram;

use config::Config;
use indexing::IndexWorker;
use media::Transcriber;
use search::Search;
use storage::VectorStore;
use telegram::BotState;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    logging::init();
    let config = Config::from_env()?;
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        model = embedding::MODEL,
        "Starting Total Recall"
    );

    let transcriber = Transcriber::new(config.llm)?;
    let VectorStore { messages, consents } =
        VectorStore::new(&config.qdrant_url, &config.qdrant_api_key, embedding::DIM).await?;
    let embedder = embedding::load(&config.hf).await?;
    let bot = teloxide::Bot::new(config.tl.token);
    let (sender, receiver) = tokio::sync::mpsc::channel(8);

    let search = Search::new(messages.clone(), embedder.clone());
    let state = BotState::new(config.tl.chat_id, sender, consents.clone(), search);
    let worker = IndexWorker::new(messages, embedder, transcriber, bot.clone());

    let (bot_result, ()) = tokio::join!(
        telegram::run(bot, state),
        worker.run(receiver, config.tl.chat_id, consents)
    );
    bot_result
}
