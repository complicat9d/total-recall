use std::env::var;

use anyhow::{Context, Result};

pub struct TLConfig {
    pub token: String,
    pub chat_id: i64,
}

pub struct HFConfig {
    pub cache_dir: String,
    pub model_file: String,
    pub tokenizer_file: String,
}

pub struct LLMConfig {
    pub api_key: String,
    pub model: String,
    pub prompt: String,
    pub max_output_tokens: i64,
}

pub struct Config {
    pub qdrant_url: String,
    pub qdrant_api_key: String,
    pub tl: TLConfig,
    pub hf: HFConfig,
    pub llm: LLMConfig,
}

fn required(key: &str) -> Result<String> {
    var(key)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("{key} not supplied"))
}

fn max_output_tokens() -> Result<i64> {
    match var("LLM_MAX_OUTPUT_TOKENS") {
        Ok(value) => value
            .trim()
            .parse::<std::num::NonZeroU32>()
            .map(|n| i64::from(n.get()))
            .context("LLM_MAX_OUTPUT_TOKENS must be a positive integer"),
        Err(std::env::VarError::NotPresent) => Ok(1024),
        Err(err) => Err(err).context("Invalid LLM_MAX_OUTPUT_TOKENS"),
    }
}

impl Config {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            qdrant_url: required("QDRANT_URL")?,
            qdrant_api_key: required("QDRANT_API_KEY")?,
            tl: TLConfig {
                token: required("TELOXIDE_TOKEN")?,
                chat_id: required("TARGET_CHAT_ID")?
                    .parse()
                    .context("Invalid TARGET_CHAT_ID")?,
            },
            hf: HFConfig {
                tokenizer_file: required("HF_TOKENIZER_FILE")?,
                model_file: required("HF_MODEL_FILE")?,
                cache_dir: required("HF_LOCAL_CACHE_DIR")?,
            },
            llm: LLMConfig {
                api_key: required("LLM_API_KEY")?,
                model: required("LLM_MODEL_NAME")?,
                max_output_tokens: max_output_tokens()?,
                prompt: std::fs::read_to_string("data/prompt.md")
                    .context("Failed to load data/prompt.md")?,
            },
        })
    }
}
