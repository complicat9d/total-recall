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
    pub username: Option<String>,
    pub media: Option<MediaDescription>,
    #[serde(default)]
    pub has_error: bool,
    #[serde(default)]
    pub error: Option<String>,
    pub file_name: Option<String>,
    pub content_type: ContentType,
    pub text: Option<String>,
    pub file_id: Option<String>,
    pub message_url: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaDescription {
    pub summary: Option<String>,
    pub details: Option<String>,
    pub visible_text: Option<String>,
    pub speech: Option<String>,
    pub entities: Vec<String>,
}

impl Message {
    pub fn passages(&self) -> Vec<String> {
        let mut out = self.semantic_passages();
        if let Some(name) = self.file_name.as_deref() {
            let name = name.trim();
            if !name.is_empty() && !out.iter().any(|s| s == name) {
                out.push(name.to_owned());
            }
        }
        out
    }

    pub fn semantic_passages(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut add = |value: &str| {
            let value = value.trim();
            if !value.is_empty() && !out.iter().any(|s| s == value) {
                out.push(value.to_owned());
            }
        };
        if let Some(text) = &self.text {
            add(text);
        }
        if let Some(m) = &self.media {
            for field in [&m.summary, &m.details, &m.visible_text, &m.speech]
                .into_iter()
                .flatten()
            {
                add(field);
            }
            add(&m.entities.join(" "));
        }
        out
    }
}
