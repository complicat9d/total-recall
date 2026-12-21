mod hf;
mod model;

use crate::config::HFConfig;

pub use hf::MODEL;
pub use model::{DIM, Embedder};

pub async fn load(config: &HFConfig) -> anyhow::Result<Embedder> {
    let repo = hf::HFModelRepo::from_config(config)?;
    let (model, tokenizer) = tokio::try_join!(
        repo.download_file(&config.model_file),
        repo.download_file(&config.tokenizer_file),
    )?;
    Embedder::new(&model, &tokenizer)
}
