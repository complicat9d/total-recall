mod query;

use crate::{embedding::Embedder, models::message::Message, storage::Messages};

pub use query::SearchQuery;

pub struct Search {
    messages: Messages,
    embedder: Embedder,
}

impl Search {
    pub fn new(messages: Messages, embedder: Embedder) -> Self {
        Self { messages, embedder }
    }

    pub async fn execute(
        &self,
        query: &SearchQuery,
        chat_id: i64,
        cursor: &str,
    ) -> anyhow::Result<(Vec<Message>, String)> {
        let embedding = if query.text.is_empty() {
            None
        } else {
            Some(self.embedder.embed(&query.text).await?)
        };
        self.messages
            .search(query, chat_id, embedding, cursor)
            .await
    }
}
