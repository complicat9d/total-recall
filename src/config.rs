use std::env::var;
use std::fs::read;

use anyhow::{Context, Result};

pub struct VSConfig {
    pub url: String,
    pub collection: String,
}

pub struct TLConfig {
    pub token: String,
    pub chat_id: i64,
}

pub struct HFConfig {
    pub cache_dir: String,
    pub owner: String,
    pub model: String,
    pub model_file: String,
    pub tokenizer_file: String,
}

pub struct LLMConfig {
    pub api_key: String,
    pub model: String,
    pub prompt: String,
    pub allow_llm_transcription: bool,
}

pub struct Config {
    pub qdrant: VSConfig,
    pub tl: TLConfig,
    pub hf: HFConfig,
    pub llm: LLMConfig,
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
                chat_id: var("TARGET_CHAT_ID")
                    .context("TARGET_CHAT_ID not supplied")?
                    .parse::<i64>()?,
            },
            hf: HFConfig {
                owner: var("HF_MODEL_OWNER").context("HF_MODEL_OWNER not supplied")?,
                model: var("HF_MODEL_NAME").context("HF_MODEL_NAME not supplied")?,
                tokenizer_file: var("HF_TOKENIZER_FILE")
                    .context("HF_TOKENIZER_FILE not supplied")?,
                model_file: var("HF_MODEL_FILE").context("HF_MODEL_NAME not supplied")?,
                cache_dir: var("HF_LOCAL_CACHE_DIR").context("HF_LOCAL_CACHE_DIR not supplied")?,
            },
            llm: LLMConfig {
                api_key: var("LLM_API_KEY").context("GEMINI_API_KEY not supplied")?,
                model: var("LLM_MODEL_NAME").context("GEMINI_API_KEY not supplied")?,
                prompt: String::from_utf8(
                    read("data/prompt.md")
                        .context("System prompt for LLM has not been provided")?,
                )?,
                allow_llm_transcription: var("ALLOW_LLM_TRANSCRIPTION")
                    .context("GEMINI_API_KEY not supplied")?
                    .parse::<bool>()?,
            },
        })
    }
}
