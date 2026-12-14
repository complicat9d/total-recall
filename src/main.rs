use std::sync::Arc;

mod config;
mod embedding;
mod models;
mod state;
mod storage;
mod telegram;

use config::Config;
use embedding::hf::HFModelRepo;
use embedding::model::Embedder;
use state::AppState;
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

    let state = Arc::new(AppState {
        storage: VectorStore::from_config(&config.qdrant).await?,
        embedder: Embedder::new(&model_path, &tokenizer_path)?,
    });
    let bot = telegram::bot::run(&config.tl, state).await?;

    Ok(())
}
