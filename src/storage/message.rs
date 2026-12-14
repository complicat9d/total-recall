use uuid::Uuid;

use super::base::VectorStoreModel;
use crate::models::message::Message;

impl VectorStoreModel for Message {
    fn point_id(&self) -> Uuid {
        let key = format!("telegram:{}:{}", self.chat_id, self.message_id);
        Uuid::new_v5(&Uuid::NAMESPACE_OID, key.as_bytes())
    }
}
