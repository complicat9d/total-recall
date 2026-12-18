use anyhow::{Context, Result};
use qdrant_client::{
    Payload, Qdrant,
    qdrant::{
        Condition, CreateCollectionBuilder, CreateFieldIndexCollectionBuilder, DeletePointsBuilder,
        Distance, FieldType, Filter, PointStruct, PointsIdsList, QueryPointsBuilder,
        UpsertPointsBuilder, VectorParamsBuilder,
    },
};

use crate::config::VSConfig;
use crate::embedding::model::DIM;
use crate::models::message::Message;

pub struct VectorStore {
    client: Qdrant,
    collection: String,
}

impl VectorStore {
    pub async fn from_config(config: &VSConfig) -> Result<Self> {
        let store = Self {
            client: Qdrant::from_url(&config.url).check_connection().build()?,
            collection: config.collection.clone(),
        };

        store.init_collection().await?;
        store.init_indexes().await?;

        Ok(store)
    }

    async fn init_collection(&self) -> Result<()> {
        if !self.client.collection_exists(&self.collection).await? {
            self.client
                .create_collection(
                    CreateCollectionBuilder::new(&self.collection)
                        .vectors_config(VectorParamsBuilder::new(DIM as u64, Distance::Cosine)),
                )
                .await?;
            tracing::info!("Created Qdrant collection");
        }

        Ok(())
    }

    async fn init_indexes(&self) -> Result<()> {
        let info = self.client.collection_info(&self.collection).await?;

        let schema = info
            .result
            .context(format!("Collection {} is missing", self.collection))?
            .payload_schema;

        if !schema.contains_key("chat_id") {
            self.client
                .create_field_index(
                    CreateFieldIndexCollectionBuilder::new(
                        &self.collection,
                        "chat_id",
                        FieldType::Integer,
                    )
                    .wait(true),
                )
                .await?;
            tracing::info!("Created chat_id index");
        }

        Ok(())
    }

    pub async fn upsert(&self, point: PointStruct) -> Result<()> {
        self.client
            .upsert_points(UpsertPointsBuilder::new(&self.collection, vec![point]).wait(true))
            .await?;
        Ok(())
    }

    // Only for edits without a replacement vector. Ordinary edits use upsert alone.
    pub async fn remove(&self, chat_id: i64, message_id: i32) -> Result<()> {
        let id = super::message::point_id(chat_id, message_id);
        self.client
            .delete_points(
                DeletePointsBuilder::new(&self.collection)
                    .points(PointsIdsList {
                        ids: vec![id.to_string().into()],
                    })
                    .wait(true),
            )
            .await?;
        Ok(())
    }

    pub async fn search(
        &self,
        embedding: Vec<f32>,
        chat_id: i64,
        limit: u64,
        offset: u64,
    ) -> Result<Vec<Message>> {
        let started = std::time::Instant::now();
        let request = QueryPointsBuilder::new(&self.collection)
            .query(embedding)
            .filter(Filter::must([Condition::matches("chat_id", chat_id)]))
            .limit(limit)
            .offset(offset)
            .with_payload(true)
            .with_vectors(false);

        let response = self.client.query(request).await?;
        tracing::debug!(
            offset,
            count = response.result.len(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            "Qdrant search completed"
        );

        response
            .result
            .into_iter()
            .map(|point| Ok(Payload::from(point.payload).deserialize::<Message>()?))
            .collect()
    }
}
