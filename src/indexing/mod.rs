mod retry;
mod worker;

use crate::{models::message::Message, storage::Permit};

pub use worker::IndexWorker;

pub enum IndexJob {
    Index(Box<Message>, Option<Permit>),
    Remove { chat_id: i64, message_id: i32 },
}
