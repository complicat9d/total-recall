use qdrant_client::Payload;
use qdrant_client::qdrant::{NamedVectors, PointStruct};
use serde::Serialize;
use uuid::Uuid;

pub const DENSE: &str = "semantic";

pub trait VectorStoreModel: Serialize {
    fn point_id(&self) -> Uuid;

    fn to_point(
        &self,
        embeddings: Vec<Vec<f32>>,
        search_text: String,
    ) -> anyhow::Result<PointStruct> {
        let mut payload = Payload::try_from(serde_json::to_value(self)?)?;

        payload.insert("search_text", search_text);
        let mut vectors = NamedVectors::default();
        if !embeddings.is_empty() {
            vectors = vectors.add_vector(DENSE, embeddings);
        }
        Ok(PointStruct::new(
            self.point_id().to_string(),
            vectors,
            payload,
        ))
    }
}
