use qdrant_client::Payload;
use qdrant_client::qdrant::PointStruct;
use serde::Serialize;
use uuid::Uuid;

pub trait VectorStoreModel: Serialize {
    fn point_id(&self) -> Uuid;

    fn to_point(&self, embedding: Vec<f32>) -> anyhow::Result<PointStruct> {
        let payload = Payload::try_from(serde_json::to_value(self)?)?;

        Ok(PointStruct::new(
            self.point_id().to_string(),
            embedding,
            payload,
        ))
    }
}
