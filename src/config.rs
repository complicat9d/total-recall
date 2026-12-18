use anyhow::{Context, Result};
use std::env::var;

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
}

pub struct Config {
    pub qdrant: VSConfig,
    pub tl: TLConfig,
    pub hf: HFConfig,
    pub llm: Option<LLMConfig>,
}

fn required(key: &str) -> Result<String> {
    var(key)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("{key} not supplied"))
}

impl LLMConfig {
    fn load(enabled: bool) -> Result<Option<Self>> {
        if !enabled {
            return Ok(None);
        }
        Ok(Some(Self {
            api_key: required("LLM_API_KEY")?,
            model: required("LLM_MODEL_NAME")?,
            prompt: std::fs::read_to_string("data/prompt.md")
                .context("Failed to load data/prompt.md")?,
        }))
    }
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let enabled = var("ALLOW_LLM_TRANSCRIPTION")
            .unwrap_or_else(|_| "false".into())
            .parse::<bool>()
            .context("Invalid ALLOW_LLM_TRANSCRIPTION")?;
        Ok(Self {
            qdrant: VSConfig {
                url: required("QDRANT_URL")?,
                collection: required("QDRANT_COLLECTION")?,
            },
            tl: TLConfig {
                token: required("TELOXIDE_TOKEN")?,
                chat_id: required("TARGET_CHAT_ID")?
                    .parse()
                    .context("Invalid TARGET_CHAT_ID")?,
            },
            hf: HFConfig {
                owner: required("HF_MODEL_OWNER")?,
                model: required("HF_MODEL_NAME")?,
                tokenizer_file: required("HF_TOKENIZER_FILE")?,
                model_file: required("HF_MODEL_FILE")?,
                cache_dir: required("HF_LOCAL_CACHE_DIR")?,
            },
            llm: LLMConfig::load(enabled)?,
        })
    }
}
