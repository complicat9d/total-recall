use anyhow::Result;
use qdrant_client::{Qdrant, qdrant::CreateCollectionBuilder};

use super::{CONSENTS, MESSAGES, consents::Consents, messages::Messages};

pub struct VectorStore {
    pub messages: Messages,
    pub consents: Consents,
}

impl VectorStore {
    pub async fn new(url: &str, api_key: &str, dimension: usize) -> Result<Self> {
        let client = Qdrant::from_url(url)
            .api_key(api_key)
            .check_connection()
            .build()?;

        for name in [MESSAGES, CONSENTS] {
            if client.collection_exists(name).await? {
                continue;
            }

            let mut collection = CreateCollectionBuilder::new(name);
            if name == MESSAGES {
                collection = collection.vectors_config(Messages::vectors(dimension));
            }
            client.create_collection(collection).await?;
        }

        Ok(Self {
            messages: Messages::new(client.clone()).await?,
            consents: Consents::load(client).await?,
        })
    }
}
