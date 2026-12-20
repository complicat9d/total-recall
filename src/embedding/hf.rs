use anyhow::{Context, Result};
use hf_hub::{HFClient, HFRepository, RepoTypeModel};

use crate::config::HFConfig;

pub const MODEL: &str = "granite-embedding-97m-multilingual-r2";

pub struct HFModelRepo {
    hf_client: HFRepository<RepoTypeModel>,
}

impl HFModelRepo {
    pub fn from_config(config: &HFConfig) -> Result<Self> {
        Ok(Self {
            hf_client: HFClient::builder()
                .cache_dir(&config.cache_dir)
                .build()
                .context("Failed to build client for HF")?
                .model("ibm-granite", MODEL),
        })
    }

    pub async fn download_file(&self, filename: &str) -> Result<std::path::PathBuf> {
        tracing::info!(filename, "Loading model artifact");
        Ok(self
            .hf_client
            .download_file()
            .filename(filename)
            .send()
            .await?)
    }
}
