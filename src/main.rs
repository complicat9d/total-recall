use moka::future::Cache;
use std::{sync::Arc, time::Duration};

mod config;
mod embedding;
mod ffmpeg;
mod logging;
mod models;
mod scheduler;
mod search;
mod state;
mod storage;
mod telegram;
mod transcription;

use config::Config;
use embedding::hf::HFModelRepo;
use embedding::model::Embedder;
use state::{BotState, SchedulerState, WorkerPayload};
use storage::vector_store::VectorStore;
use transcription::Transcriber;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    logging::init();
    let config = Config::from_env()?;
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        model = embedding::hf::MODEL,
        transcription = config.llm.is_some(),
        "Starting Total Recall"
    );

    let hf = HFModelRepo::from_config(&config.hf)?;
    let (model_path, tokenizer_path) = tokio::try_join!(
        hf.download_file(&config.hf.model_file),
        hf.download_file(&config.hf.tokenizer_file),
    )?;
    let (sender, receiver) = tokio::sync::mpsc::channel::<WorkerPayload>(8);
    let transcriber = config.llm.map(Transcriber::new).transpose()?;
    let vector_store = Arc::new(VectorStore::new(&config.qdrant_url).await?);
    let embedder = Embedder::new(&model_path, &tokenizer_path)?;
    let bot = teloxide::Bot::new(config.tl.token);
    let bot_state = Arc::new(BotState {
        sender,
        vector_store: vector_store.clone(),
        embedder: embedder.clone(),
        chat_id: config.tl.chat_id,
        profiles: Cache::builder()
            .max_capacity(10_000)
            .time_to_live(Duration::from_secs(24 * 3600))
            .build(),
        profile_requests: tokio::sync::Semaphore::new(4),
    });
    let worker = SchedulerState {
        receiver,
        vector_store,
        embedder,
        bot: bot.clone(),
        transcriber,
    };
    let (bot_result, _) = tokio::join!(
        telegram::bot::run(bot, bot_state),
        scheduler::worker::run(worker),
    );
    bot_result
}
