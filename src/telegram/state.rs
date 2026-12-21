use std::{collections::HashSet, time::Duration};

use futures::{StreamExt, stream};
use moka::future::Cache;
use teloxide::{
    Bot,
    requests::Requester,
    types::{ChatId, User, UserId},
};
use tokio::sync::{Semaphore, mpsc::Sender};

use crate::{indexing::IndexJob, models::message::Message, search::Search, storage::Consents};

const PROFILE_CONCURRENCY: usize = 4;

pub struct BotState {
    pub(super) chat_id: i64,
    pub(super) sender: Sender<IndexJob>,
    pub(super) consents: Consents,
    pub(super) search: Search,
    pub(super) profiles: Cache<UserId, User>,
    profile_requests: Semaphore,
}

impl BotState {
    pub fn new(chat_id: i64, sender: Sender<IndexJob>, consents: Consents, search: Search) -> Self {
        Self {
            chat_id,
            sender,
            consents,
            search,
            profiles: Cache::builder()
                .max_capacity(10_000)
                .time_to_live(Duration::from_secs(24 * 3600))
                .build(),
            profile_requests: Semaphore::new(PROFILE_CONCURRENCY),
        }
    }

    pub(super) async fn fetch_profiles(&self, bot: &Bot, hits: &[Message]) {
        let missing: HashSet<_> = hits
            .iter()
            .map(|hit| UserId(hit.user_id))
            .filter(|id| !self.profiles.contains_key(id))
            .collect();

        tracing::trace!(missing = missing.len(), hits = hits.len(), "Profile lookup");
        let lookups =
            stream::iter(missing).for_each_concurrent(PROFILE_CONCURRENCY, |id| async move {
                self.profiles
                    .optionally_get_with(id, async {
                        let _permit = self.profile_requests.acquire().await.ok()?;
                        match bot.get_chat_member(ChatId(self.chat_id), id).await {
                            Ok(member) => Some(member.user),
                            Err(_) => {
                                tracing::trace!("Profile lookup failed");
                                None
                            }
                        }
                    })
                    .await;
            });
        if tokio::time::timeout(Duration::from_millis(750), lookups)
            .await
            .is_err()
        {
            tracing::debug!("Profile lookup timed out, using fallback names");
        }
    }
}
