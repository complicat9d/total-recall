use std::{path::Path, sync::Arc};

use anyhow::{Context, Result};
use ort::{session::Session, value::Tensor};
use tokenizers::{Tokenizer, TruncationParams};
use tokio::{sync::Mutex, task::spawn_blocking};

pub const DIM: usize = 384;
const MAX_TOKENS: usize = 512;

#[derive(Clone)]
pub struct Embedder {
    inner: Arc<Mutex<Model>>,
}

struct Model {
    session: Session,
    tokenizer: Tokenizer,
}

impl Embedder {
    fn create_session(model_path: &Path) -> ort::Result<Session> {
        let env = ort::init().build()?;

        Session::builder(&env)?
            .with_intra_threads(2)?
            .with_inter_threads(1)?
            .commit_from_file(model_path)
    }

    pub fn new(model_path: &Path, tokenizer_path: &Path) -> Result<Self> {
        let session = Self::create_session(model_path)?;
        let mut tokenizer =
            Tokenizer::from_file(tokenizer_path).map_err(anyhow::Error::from_boxed)?;

        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: MAX_TOKENS,
                stride: 32,
                ..Default::default()
            }))
            .map_err(anyhow::Error::from_boxed)?;
        tracing::info!(
            max_tokens = MAX_TOKENS,
            intra_threads = 2,
            "Embedding session ready"
        );
        Ok(Self {
            inner: Arc::new(Mutex::new(Model { session, tokenizer })),
        })
    }

    pub async fn embed(&self, text: &str) -> Result<Vec<f32>> {
        Ok(self.encode_chunks(text, 1).await?.remove(0))
    }

    pub async fn encode_chunks(&self, text: &str, limit: usize) -> Result<Vec<Vec<f32>>> {
        let started = std::time::Instant::now();
        let mut model = self.inner.clone().lock_owned().await;
        let lock_wait_us = started.elapsed().as_micros() as u64;
        let started = std::time::Instant::now();
        let text = text.to_owned();

        let embedding = spawn_blocking(move || {
            let encoding = model
                .tokenizer
                .encode(text, true)
                .map_err(anyhow::Error::from_boxed)
                .context("Tokenizer failed")?;
            std::iter::once(&encoding)
                .chain(encoding.get_overflowing())
                .take(limit)
                .map(|part| model.encode(part).context("ONNX inference failed"))
                .collect::<Result<Vec<_>>>()
        })
        .await
        .context("Embedding task failed")??;
        tracing::trace!(
            lock_wait_us,
            inference_us = started.elapsed().as_micros() as u64,
            "Embedding generated"
        );
        Ok(embedding)
    }
}

impl Model {
    fn encode(&mut self, encoding: &tokenizers::Encoding) -> Result<Vec<f32>> {
        let ids: Vec<i64> = encoding.get_ids().iter().copied().map(i64::from).collect();
        let mask: Vec<i64> = encoding
            .get_attention_mask()
            .iter()
            .copied()
            .map(i64::from)
            .collect();
        let tokens = ids.len();
        let input_shape = [1, tokens];

        let outputs = self.session.run(ort::inputs! {
            "input_ids" => Tensor::from_array((input_shape, ids))?,
            "attention_mask" => Tensor::from_array((input_shape, mask))?,
        })?;

        let (_, data) = outputs[0].try_extract_tensor::<f32>()?;
        // Granite 97M uses the first token (CLS).
        let vector = data.get(..DIM).context("Invalid embedding dimension")?;
        anyhow::ensure!(vector.iter().all(|v| v.is_finite()), "Non-finite embedding");
        Ok(vector.to_vec())
    }
}
