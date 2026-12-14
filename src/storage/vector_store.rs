use anyhow::{Context, Result};
use qdrant_client::{
    Qdrant,
    qdrant::{
        CreateCollectionBuilder, CreateFieldIndexCollectionBuilder, Distance, FieldType,
        VectorParamsBuilder,
    },
};

use crate::config::VSConfig;

const PAYLOAD_INDEXES: &[(&str, FieldType)] = &[
    ("chat_id", FieldType::Integer),
    ("user_id", FieldType::Integer),
    ("content_type", FieldType::Keyword),
];

pub struct VectorStore {
    vs: Qdrant,
    collection: String,
}

impl VectorStore {
    pub async fn from_config(config: &VSConfig) -> Result<Self> {
        let store = Self {
            vs: Qdrant::from_url(&config.url).check_connection().build()?,
            collection: config.collection.clone(),
        };

        store.init_collection().await?;
        store.init_indexes().await?;

        Ok(store)
    }

    async fn init_collection(&self) -> Result<()> {
        if !self.vs.collection_exists(&self.collection).await? {
            self.vs
                .create_collection(
                    CreateCollectionBuilder::new(&self.collection)
                        .vectors_config(VectorParamsBuilder::new(384, Distance::Cosine)),
                )
                .await?;
        }

        Ok(())
    }

    async fn init_indexes(&self) -> Result<()> {
        let info = self.vs.collection_info(&self.collection).await?;

        let schema = info
            .result
            .context(format!("Collection {} is missing", self.collection))?
            .payload_schema;

        for &(field, field_type) in PAYLOAD_INDEXES {
            if !schema.contains_key(field) {
                self.vs
                    .create_field_index(
                        CreateFieldIndexCollectionBuilder::new(&self.collection, field, field_type)
                            .wait(true),
                    )
                    .await?;
            }
        }

        Ok(())
    }
}
