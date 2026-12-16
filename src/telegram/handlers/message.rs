use std::sync::Arc;

use anyhow::{Context, Result};
use teloxide::{
    net::Download,
    prelude::*,
    types::{MediaKind, MessageKind},
};

use crate::models::message::{ContentType, Message as StoredMessage};
use crate::state::{BotState, WorkerPayload};

pub async fn handle_message(message: Message, state: Arc<BotState>, bot: Bot) -> Result<()> {
    let message_url = message.url().map(|url| url.to_string());
    let updated_at = message.edit_date().copied();

    let MessageKind::Common(common) = message.kind else {
        return Ok(());
    };

    let Some(user) = message.from else {
        return Ok(());
    };

    state.profiles.write().await.insert(user.id, user.clone());

    let (content_type, file_id, text) = match common.media_kind {
        MediaKind::Text(content) => (ContentType::Text, None, Some(content.text)),

        MediaKind::Photo(mut content) => {
            let photo = content.photo.pop().context("Photo has no file sizes")?;

            (ContentType::Photo, Some(photo.file.id), content.caption)
        }

        MediaKind::Video(content) => (
            ContentType::Video,
            Some(content.video.file.id),
            content.caption.or(content.video.file_name),
        ),

        MediaKind::VideoNote(content) => (
            ContentType::VideoNote,
            Some(content.video_note.file.id),
            None,
        ),

        MediaKind::Audio(content) => (
            ContentType::Audio,
            Some(content.audio.file.id),
            content.caption.or(content.audio.file_name),
        ),

        MediaKind::Document(content) => (
            ContentType::Document,
            Some(content.document.file.id),
            content.caption.or(content.document.file_name),
        ),

        MediaKind::Animation(content) => {
            let animation = content.animation;

            let content_type = match animation.mime_type.as_ref() {
                Some(mime) if mime.essence_str() == "image/gif" => ContentType::Gif,
                _ => ContentType::Mpeg4Gif,
            };

            (
                content_type,
                Some(animation.file.id),
                content.caption.or(animation.file_name),
            )
        }

        _ => return Ok(()),
    };

    let permit = state.sender.reserve().await?;

    let buffer = if let Some(id) = &file_id {
        let file = bot.get_file(id.clone()).await?;
        let mut buffer = Vec::new();

        bot.download_file(&file.path, &mut buffer).await?;

        Some(buffer)
    } else {
        None
    };

    let stored_message = StoredMessage {
        chat_id: message.chat.id.0,
        message_id: message.id.0,
        user_id: user.id.0,
        content_type,
        text,
        file_id: file_id.map(|id| id.0),
        message_url,
        created_at: message.date,
        updated_at,
    };

    permit.send(WorkerPayload {
        message: stored_message,
        buffer,
    });

    Ok(())
}
