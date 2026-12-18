use uuid::Uuid;

use super::base::VectorStoreModel;
use crate::models::message::Message;

pub fn point_id(chat_id: i64, message_id: i32) -> Uuid {
    let key = format!("telegram:{chat_id}:{message_id}");
    Uuid::new_v5(&Uuid::NAMESPACE_OID, key.as_bytes())
}

impl VectorStoreModel for Message {
    fn point_id(&self) -> Uuid {
        point_id(self.chat_id, self.message_id)
    }
}
