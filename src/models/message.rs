use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentType {
    Text,
    Photo,
    Video,
    VideoNote,
    Document,
    Audio,
    Gif,
    Mpeg4Gif,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub chat_id: i64,
    pub message_id: i32,
    pub user_id: u64,
    pub content_type: ContentType,
    pub text: Option<String>,
    pub file_id: Option<String>,
    pub message_url: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: Option<DateTime<Utc>>,
}
