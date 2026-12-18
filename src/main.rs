use std::sync::Arc;

mod config;
mod embedding;
mod ffmpeg;
mod models;
mod scheduler;
mod state;
mod storage;
mod telegram;
mod utils;

use config::Config;
use embedding::hf::HFModelRepo;
use embedding::model::Embedder;
use gemini_rust::Gemini;
use state::{BotState, SchedulerState, WorkerPayload};
use storage::vector_store::VectorStore;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let config = Config::from_env()?;
    let hf = HFModelRepo::from_config(&config.hf)?;
    let (model_path, tokenizer_path) = tokio::try_join!(
        hf.download_file(&config.hf.model_file),
        hf.download_file(&config.hf.tokenizer_file),
    )?;

    let (sender, receiver) = tokio::sync::mpsc::channel::<WorkerPayload>(8);
    let llm = Gemini::new(&config.llm.api_key)?;
    let vector_store = Arc::new(VectorStore::from_config(&config.qdrant).await?);
    let embedder = Embedder::new(&model_path, &tokenizer_path)?;

    let bot_state = Arc::new(BotState {
        sender,
        vector_store: vector_store.clone(),
        embedder: embedder.clone(),
        chat_id: config.tl.chat_id.clone(),
        profiles: Default::default(),
    });

    let mut scheduler_state = SchedulerState {
        receiver,
        vector_store,
        embedder,
        llm,
    };

    let (bot_result, _) = tokio::join!(
        telegram::bot::run(&config.tl, bot_state),
        scheduler::worker::run(&mut scheduler_state, &config.llm),
    );

    bot_result?;

    Ok(())
}
