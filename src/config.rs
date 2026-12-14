use std::env::var;

use anyhow::{Context, Result};

pub struct VSConfig {
    pub url: String,
    pub collection: String,
}

pub struct TLConfig {
    pub token: String,
}

pub struct HFConfig {
    pub cache_dir: String,
    pub owner: String,
    pub model: String,
    pub model_file: String,
    pub tokenizer_file: String,
}

pub struct Config {
    pub qdrant: VSConfig,
    pub tl: TLConfig,
    pub hf: HFConfig,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            qdrant: VSConfig {
                url: var("QDRANT_URL").context("QDRANT_URL not supplied")?,
                collection: var("QDRANT_COLLECTION").context("QDRANT_COLLECTION not supplied")?,
            },
            tl: TLConfig {
                token: var("TELOXIDE_TOKEN").context("TELOXIDE_TOKEN not supplied")?,
            },
            hf: HFConfig {
                owner: var("HF_MODEL_OWNER").context("HF_MODEL_OWNER not supplied")?,
                model: var("HF_MODEL_NAME").context("HF_MODEL_NAME not supplied")?,
                tokenizer_file: var("HF_TOKENIZER_FILE")
                    .context("HF_TOKENIZER_FILE not supplied")?,
                model_file: var("HF_MODEL_FILE").context("HF_MODEL_NAME not supplied")?,
                cache_dir: var("HF_LOCAL_CACHE_DIR").context("HF_LOCAL_CACHE_DIR not supplied")?,
            },
        })
    }
}
