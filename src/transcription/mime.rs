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

use crate::ffmpeg::{compress_audio, compress_video};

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

pub async fn get_content(buffer: &[u8]) -> Result<InteractionContent> {
    let mime_type = get_mime_type::<MediaMimeType>(buffer)?;

    match &mime_type {
        MediaMimeType::Audio(kind) => tracing::trace!(?kind, "Preparing audio"),
        MediaMimeType::Video(kind) => tracing::trace!(?kind, "Preparing video"),
        _ => {}
    }
    Ok(match mime_type {
        MediaMimeType::Image(ImageMimeType::Gif) | MediaMimeType::Video(_) => {
            let compressed = compress_video(buffer, 120, 3, 640, 28).await?;

            InteractionContent::Video {
                data: Some(STANDARD.encode(compressed)),
                mime_type: Some(VideoMimeType::Mp4),
                uri: None,
                resolution: None,
            }
        }

        MediaMimeType::Audio(_) => {
            let compressed = compress_audio(buffer, 120, 48).await?;

            InteractionContent::audio(STANDARD.encode(compressed), AudioMimeType::Mpeg)
        }

        MediaMimeType::Image(mime) => InteractionContent::image(STANDARD.encode(buffer), mime),

        MediaMimeType::Document(mime) => {
            InteractionContent::document(STANDARD.encode(buffer), mime)
        }
    })
}
