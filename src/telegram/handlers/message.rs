use std::sync::Arc;

use anyhow::{Context, Result};
use teloxide::{
    prelude::*,
    types::{Me, MediaKind, MessageEntityKind, MessageKind},
};

use crate::models::message::{ContentType, Message as StoredMessage};
use crate::{indexing::IndexJob, telegram::BotState};

fn is_command(message: &Message) -> bool {
    message.entities().is_some_and(|entities| {
        entities
            .iter()
            .any(|e| e.offset == 0 && e.kind == MessageEntityKind::BotCommand)
    })
}

fn in_scope(message: &Message, target: i64) -> bool {
    message.chat.id.0 == target && message.from.is_some()
}

pub async fn handle_message(message: Message, state: Arc<BotState>, me: Me) -> Result<()> {
    if message.via_bot.as_ref().is_some_and(|bot| bot.id == me.id) {
        return Ok(());
    }

    if !in_scope(&message, state.chat_id) {
        return Ok(());
    }
    let personal =
        message.sender_chat.is_none() && message.from.as_ref().is_some_and(|user| !user.is_bot);
    let edited = message.edit_date().is_some();
    let remove = IndexJob::Remove {
        chat_id: message.chat.id.0,
        message_id: message.id.0,
    };
    if is_command(&message) {
        if edited {
            state.sender.send(remove).await?;
        }
        return Ok(());
    }

    let message_url = message.url().map(|url| url.to_string());
    let updated_at = message.edit_date().copied();

    let MessageKind::Common(common) = message.kind else {
        return Ok(());
    };

    let Some(user) = message.from else {
        return Ok(());
    };

    let user_id = user.id.0;
    let username = user.username.as_deref().map(str::to_ascii_lowercase);
    state.profiles.insert(user.id, user).await;

    let (content_type, file_id, text, file_name) = match common.media_kind {
        MediaKind::Text(content) => (ContentType::Text, None, Some(content.text), None),

        MediaKind::Photo(mut content) => {
            let photo = content.photo.pop().context("Photo has no file sizes")?;

            (
                ContentType::Photo,
                Some(photo.file.id),
                content.caption,
                None,
            )
        }

        MediaKind::Video(content) => (
            ContentType::Video,
            Some(content.video.file.id),
            content.caption,
            content.video.file_name,
        ),

        MediaKind::VideoNote(content) => (
            ContentType::VideoNote,
            Some(content.video_note.file.id),
            None,
            None,
        ),

        MediaKind::Audio(content) => (
            ContentType::Audio,
            Some(content.audio.file.id),
            content.caption,
            content.audio.file_name,
        ),

        MediaKind::Document(content) => (
            ContentType::Document,
            Some(content.document.file.id),
            content.caption,
            content.document.file_name,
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
                content.caption,
                animation.file_name,
            )
        }

        _ => {
            if edited {
                state.sender.send(remove).await?;
            }
            return Ok(());
        }
    };

    let permit = if personal && file_id.is_some() {
        state.consents.permit(user_id).await
    } else {
        None
    };
    let stored_message = StoredMessage {
        chat_id: message.chat.id.0,
        message_id: message.id.0,
        user_id,
        username,
        media: None,
        has_error: false,
        error: None,
        file_name,
        content_type,
        text,
        file_id: file_id.map(|id| id.0),
        message_url,
        created_at: message.date,
        updated_at,
    };

    let started = std::time::Instant::now();
    state
        .sender
        .send(IndexJob::Index(Box::new(stored_message), permit))
        .await?;
    tracing::debug!(message_id = message.id.0, kind = ?content_type, edited,
        remaining_slots = state.sender.capacity(), wait_ms = started.elapsed().as_millis() as u64,
        "Queued message");
    Ok(())
}
