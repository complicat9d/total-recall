use std::{path::Path, sync::Arc};

use anyhow::Result;
use ort::{session::Session, value::Tensor};
use tokenizers::Tokenizer;
use tokio::{sync::Mutex, task::spawn_blocking};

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
        let tokenizer = Tokenizer::from_file(tokenizer_path).map_err(anyhow::Error::from_boxed)?;

        Ok(Self {
            inner: Arc::new(Mutex::new(Model { session, tokenizer })),
        })
    }

    pub async fn embed(&self, text: &str) -> Result<Vec<f32>> {
        let mut model = self.inner.clone().lock_owned().await;
        let text = text.to_owned();

        spawn_blocking(move || {
            let (ids, mask) = model.tokenize(&text)?;
            model.encode(ids, mask)
        })
        .await?
    }
}

impl Model {
    fn tokenize(&self, text: &str) -> Result<(Vec<i64>, Vec<i64>)> {
        let encoding = self
            .tokenizer
            .encode(text, true)
            .map_err(anyhow::Error::from_boxed)?;

        let ids = encoding.get_ids().iter().copied().map(i64::from).collect();

        let mask = encoding
            .get_attention_mask()
            .iter()
            .copied()
            .map(i64::from)
            .collect();

        Ok((ids, mask))
    }

    fn encode(&mut self, ids: Vec<i64>, mask: Vec<i64>) -> Result<Vec<f32>> {
        const DIM: usize = 384;

        let tokens = ids.len();
        let input_shape = [1, tokens];

        let outputs = self.session.run(ort::inputs! {
            "input_ids" => Tensor::from_array((input_shape, ids))?,
            "attention_mask" => Tensor::from_array((input_shape, mask))?,
        })?;

        let (shape, data) = outputs[0].try_extract_tensor::<f32>()?;

        anyhow::ensure!(
            shape[..] == [1, DIM as i64]
                || (tokens > 0 && shape[..] == [1, tokens as i64, DIM as i64]),
            "Unexpected embedding shape: {shape:?}"
        );

        Ok(data[..DIM].to_vec())
    }
}
