use std::{collections::HashMap, sync::Arc};

use anyhow::{Result, ensure};
use chrono::{DateTime, Utc};
use qdrant_client::{
    Payload, Qdrant,
    qdrant::{NamedVectors, PointStruct, ScrollPointsBuilder, UpdateStatus, UpsertPointsBuilder},
};
use tokio::sync::{Mutex, watch};

use super::{CONSENTS, PAGE};
use crate::models::consent::Consent;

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

pub struct Permit(watch::Receiver<Consent>);

impl Permit {
    pub fn valid(&self) -> bool {
        matches!(self.0.has_changed(), Ok(false))
    }

    pub fn covers(&self, posted_at: DateTime<Utc>) -> bool {
        self.valid() && self.0.borrow().revoked_at.is_none_or(|t| posted_at > t)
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

#[derive(Clone)]
pub struct Consents {
    client: Qdrant,
    users: Arc<Mutex<HashMap<u64, watch::Sender<Consent>>>>,
}

impl Consents {
    pub(super) async fn load(client: Qdrant) -> Result<Self> {
        let mut users = HashMap::new();
        let mut offset = None;
        loop {
            let mut request = ScrollPointsBuilder::new(CONSENTS)
                .limit(PAGE as u32)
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
                users.insert(row.user_id, watch::channel(row).0);
            }
            offset = page.next_page_offset;
            if offset.is_none() {
                break;
            }
        }
        tracing::info!(users = users.len(), "Loaded transcription consents");
        Ok(Self {
            client,
            users: Arc::new(Mutex::new(users)),
        })
    }

    pub async fn contains(&self, user_id: u64) -> bool {
        self.users.lock().await.contains_key(&user_id)
    }

    pub async fn permit(&self, user_id: u64) -> Option<Permit> {
        let users = self.users.lock().await;
        let status = users.get(&user_id)?;
        status
            .borrow()
            .consent_given
            .then(|| Permit(status.subscribe()))
    }

    pub async fn set(&self, user_id: u64, consent_given: bool) -> Result<()> {
        let mut users = self.users.lock().await;
        let status = users.entry(user_id).or_insert_with(|| {
            watch::channel(Consent {
                user_id,
                consent_given: false,
                revoked_at: None,
            })
            .0
        });
        let mut row = *status.borrow();
        row.consent_given = consent_given;
        // Revoke locally before the write, but only grant after confirmation.
        if !consent_given {
            row.revoked_at = Some(Utc::now());
            status.send_replace(row);
        }
        let point = row.point()?;
        let response = self
            .client
            .upsert_points(UpsertPointsBuilder::new(CONSENTS, vec![point]).wait(true))
            .await?;
        ensure!(
            response
                .result
                .is_some_and(|r| r.status() == UpdateStatus::Completed),
            "Consent write was not confirmed"
        );
        if consent_given && !status.borrow().consent_given {
            status.send_replace(row);
        }
        Ok(())
    }
}
