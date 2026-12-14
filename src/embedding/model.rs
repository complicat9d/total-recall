use std::path::Path;

use anyhow::Result;
use ort::{
    session::Session,
    value::{Shape, Tensor},
};
use tokenizers::Tokenizer;

pub struct Embedder {
    session: Session,
    tokenizer: Tokenizer,
}

impl Embedder {
    pub fn new(model_path: &Path, tokenizer_path: &Path) -> Result<Self> {
        let env = ort::init().build()?;

        let session = Session::builder(&env)?.commit_from_file(model_path)?;

        let tokenizer = Tokenizer::from_file(tokenizer_path).map_err(anyhow::Error::from_boxed)?;

        Ok(Self { session, tokenizer })
    }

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

    fn encode(&mut self, ids: Vec<i64>, mask: Vec<i64>) -> Result<(Shape, Vec<f32>)> {
        let shape = [1, ids.len()];

        let outputs = self.session.run(ort::inputs! {
            "input_ids" => Tensor::from_array((shape, ids))?,
            "attention_mask" => Tensor::from_array((shape, mask))?,
        })?;

        let (shape, data) = outputs[0].try_extract_tensor::<f32>()?;

        Ok((shape.clone(), data.to_vec()))
    }

    pub fn embed(&mut self, text: &str) -> Result<Vec<f32>> {
        let (ids, mask) = self.tokenize(text)?;
        let (_, data) = self.encode(ids, mask)?;

        Ok(data)
    }
}
