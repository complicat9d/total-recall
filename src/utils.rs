use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use gemini_rust::{
    AudioMimeType, DocumentMimeType, ImageMimeType, InteractionContent, VideoMimeType,
};
use serde::{
    Deserialize,
    de::{
        DeserializeOwned,
        value::{Error, StrDeserializer},
    },
};

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum MediaMimeType {
    Image(ImageMimeType),
    Audio(AudioMimeType),
    Video(VideoMimeType),
    Document(DocumentMimeType),
}

pub fn get_mime_type<T: DeserializeOwned>(buffer: &[u8]) -> Result<T> {
    let mut mime = infer::get(buffer).context("Unknown MIME type")?.mime_type();

    mime = match mime {
        "audio/x-wav" => "audio/wav",
        "audio/x-flac" => "audio/flac",
        "audio/x-aiff" => "audio/aiff",
        "video/x-msvideo" => "video/avi",
        other => other,
    };

    Ok(T::deserialize(StrDeserializer::<Error>::new(mime))?)
}

pub fn get_content(buffer: &[u8]) -> Result<InteractionContent> {
    let mime_type = get_mime_type::<MediaMimeType>(buffer)?;
    let data = STANDARD.encode(buffer);

    Ok(match mime_type {
        MediaMimeType::Image(mime) => InteractionContent::image(data, mime),

        MediaMimeType::Audio(mime) => InteractionContent::audio(data, mime),

        MediaMimeType::Document(mime) => InteractionContent::document(data, mime),

        MediaMimeType::Video(mime) => InteractionContent::Video {
            data: Some(data),
            mime_type: Some(mime),
            uri: None,
            resolution: None,
        },
    })
}
