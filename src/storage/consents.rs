use std::collections::HashMap;

use anyhow::{Result, ensure};
use qdrant_client::{
    Payload, Qdrant,
    qdrant::{
        CreateCollectionBuilder, NamedVectors, PointStruct, ScrollPointsBuilder, UpdateStatus,
        UpsertPointsBuilder,
    },
};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, watch};

const COLLECTION: &str = "consents";
const PAGE: u32 = 1024;

#[derive(Deserialize, Serialize)]
struct Consent {
    user_id: u64,
    consent_given: bool,
}

impl Consent {
    fn point(&self) -> Result<PointStruct> {
        let payload = Payload::try_from(serde_json::to_value(self)?)?;
        Ok(PointStruct::new(
            self.user_id,
            NamedVectors::default(),
            payload,
        ))
    }
}

pub struct Permit(watch::Receiver<bool>);

impl Permit {
    pub fn valid(&self) -> bool {
        matches!(self.0.has_changed(), Ok(false))
    }

    pub async fn until_revoked<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        let mut status = self.0.clone();
        tokio::select! {
            biased;
            _ = status.changed() => None,
            result = work => Some(result),
        }
    }
}

pub struct Consents {
    client: Qdrant,
    users: Mutex<HashMap<u64, watch::Sender<bool>>>,
}

impl Consents {
    pub async fn load(client: Qdrant) -> Result<Self> {
        if !client.collection_exists(COLLECTION).await? {
            client
                .create_collection(CreateCollectionBuilder::new(COLLECTION))
                .await?;
        }
        let mut users = HashMap::new();
        let mut offset = None;
        loop {
            let mut request = ScrollPointsBuilder::new(COLLECTION)
                .limit(PAGE)
                .with_payload(true)
                .with_vectors(false);
            if let Some(id) = offset {
                request = request.offset(id);
            }
            let page = client.scroll(request).await?;
            for point in page.result {
                let row = Payload::from(point.payload).deserialize::<Consent>()?;
                ensure!(
                    point.id == Some(row.user_id.into()),
                    "Invalid consent point ID"
                );
                users.insert(row.user_id, watch::channel(row.consent_given).0);
            }
            offset = page.next_page_offset;
            if offset.is_none() {
                break;
            }
        }
        tracing::info!(users = users.len(), "Loaded transcription consents");
        Ok(Self {
            client,
            users: Mutex::new(users),
        })
    }

    pub async fn contains(&self, user_id: u64) -> bool {
        self.users.lock().await.contains_key(&user_id)
    }

    pub async fn permit(&self, user_id: u64) -> Option<Permit> {
        let users = self.users.lock().await;
        let status = users.get(&user_id)?;
        (*status.borrow()).then(|| Permit(status.subscribe()))
    }

    pub async fn set(&self, user_id: u64, consent_given: bool) -> Result<()> {
        let point = Consent {
            user_id,
            consent_given,
        }
        .point()?;
        let mut users = self.users.lock().await;
        let status = users
            .entry(user_id)
            .or_insert_with(|| watch::channel(false).0);
        if !consent_given && *status.borrow() {
            status.send_replace(false);
        }
        let response = self
            .client
            .upsert_points(UpsertPointsBuilder::new(COLLECTION, vec![point]).wait(true))
            .await?;
        ensure!(
            response
                .result
                .is_some_and(|r| r.status() == UpdateStatus::Completed),
            "Consent write was not confirmed"
        );
        if consent_given && !*status.borrow() {
            status.send_replace(true);
        }
        Ok(())
    }
}
