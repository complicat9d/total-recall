use std::sync::Arc;

use moka::future::Cache;
use teloxide::{
    Bot,
    types::{User, UserId},
};
use tokio::sync::{
    Semaphore,
    mpsc::{Receiver, Sender},
};

use crate::embedding::model::Embedder;
use crate::models::message::Message;
use crate::storage::consents::{Consents, Permit};
use crate::storage::vector_store::VectorStore;
use crate::transcription::Transcriber;

pub enum WorkerPayload {
    Index(Box<Message>, Option<Permit>),
    Remove { chat_id: i64, message_id: i32 },
}

pub struct BotState {
    pub consents: Consents,
    pub sender: Sender<WorkerPayload>,
    pub vector_store: Arc<VectorStore>,
    pub embedder: Embedder,
    pub chat_id: i64,
    pub profiles: Cache<UserId, User>,
    pub profile_requests: Semaphore,
}

pub struct SchedulerState {
    pub vector_store: Arc<VectorStore>,
    pub embedder: Embedder,
    pub transcriber: Transcriber,
    pub bot: Bot,
    pub receiver: Receiver<WorkerPayload>,
}
