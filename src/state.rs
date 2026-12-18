use std::{collections::HashMap, sync::Arc};

use gemini_rust::Gemini;
use teloxide::types::{User, UserId};
use tokio::sync::{
    RwLock,
    mpsc::{Receiver, Sender},
};

use crate::embedding::model::Embedder;
use crate::models::message::Message;
use crate::storage::vector_store::VectorStore;

pub struct WorkerPayload {
    pub message: Message,
    pub buffer: Option<Vec<u8>>,
}

pub struct BotState {
    pub sender: Sender<WorkerPayload>,
    pub vector_store: Arc<VectorStore>,
    pub embedder: Embedder,
    pub chat_id: i64,
    pub profiles: RwLock<HashMap<UserId, User>>,
}

pub struct SchedulerState {
    pub vector_store: Arc<VectorStore>,
    pub embedder: Embedder,
    pub llm: Gemini,
    pub receiver: Receiver<WorkerPayload>,
}
