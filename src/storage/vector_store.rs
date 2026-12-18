use anyhow::{Context, Result};
use qdrant_client::{
    Payload, Qdrant,
    qdrant::{
        Condition, CreateCollectionBuilder, CreateFieldIndexCollectionBuilder, Distance, FieldType,
        Filter, QueryPointsBuilder, VectorParamsBuilder,
    },
};

use crate::config::VSConfig;
use crate::models::message::Message;

const PAYLOAD_INDEXES: &[(&str, FieldType)] = &[
    ("chat_id", FieldType::Integer),
    ("user_id", FieldType::Integer),
    ("content_type", FieldType::Keyword),
];

#[derive(Debug)]
pub struct SearchResult {
    pub message: Message,
    pub score: f32,
}

pub struct VectorStore {
    pub client: Qdrant,
    pub collection: String,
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
                        .vectors_config(VectorParamsBuilder::new(384, Distance::Cosine)),
                )
                .await?;
        }

        Ok(())
    }

    async fn init_indexes(&self) -> Result<()> {
        let info = self.client.collection_info(&self.collection).await?;

        let schema = info
            .result
            .context(format!("Collection {} is missing", self.collection))?
            .payload_schema;

        for &(field, field_type) in PAYLOAD_INDEXES {
            if !schema.contains_key(field) {
                self.client
                    .create_field_index(
                        CreateFieldIndexCollectionBuilder::new(&self.collection, field, field_type)
                            .wait(true),
                    )
                    .await?;
            }
        }

        Ok(())
    }

    pub async fn search(
        &self,
        embedding: Vec<f32>,
        chat_id: i64,
        limit: u64,
        offset: u64,
    ) -> Result<Vec<SearchResult>> {
        let request = QueryPointsBuilder::new(&self.collection)
            .query(embedding)
            .filter(Filter::must([Condition::matches("chat_id", chat_id)]))
            .limit(limit)
            .offset(offset)
            .with_payload(true)
            .with_vectors(false);

        let response = self.client.query(request).await?;

        response
            .result
            .into_iter()
            .map(|point| {
                let message = Payload::from(point.payload).deserialize::<Message>()?;

                Ok(SearchResult {
                    message,
                    score: point.score,
                })
            })
            .collect()
    }
}
