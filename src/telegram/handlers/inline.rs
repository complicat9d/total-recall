use std::{
    collections::HashSet,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Result;
use futures::{StreamExt, stream};
use teloxide::{
    prelude::*,
    types::{
        FileId, InlineKeyboardButton, InlineKeyboardMarkup, InlineQueryResult,
        InlineQueryResultArticle, InlineQueryResultCachedGif, InlineQueryResultCachedMpeg4Gif,
        InlineQueryResultCachedPhoto, InlineQueryResultCachedVideo, InputMessageContent,
        InputMessageContentText, User, UserId,
    },
};

use crate::models::message::{ContentType, Message as StoredMessage};
use crate::state::BotState;

const PAGE_SIZE: u64 = 50;

async fn fetch_profiles(bot: &Bot, state: &BotState, hits: &[StoredMessage]) {
    let missing: HashSet<_> = hits
        .iter()
        .map(|hit| UserId(hit.user_id))
        .filter(|id| !state.profiles.contains_key(id))
        .collect();

    tracing::trace!(missing = missing.len(), hits = hits.len(), "Profile lookup");
    let lookups = stream::iter(missing).for_each_concurrent(4, |id| async move {
        // Coalesce concurrent misses for one author. A failed request stays uncached.
        state
            .profiles
            .optionally_get_with(id, async {
                let _permit = state.profile_requests.acquire().await.ok()?;
                match bot.get_chat_member(ChatId(state.chat_id), id).await {
                    Ok(member) => Some(member.user),
                    Err(_) => {
                        tracing::trace!("Profile lookup failed");
                        None
                    }
                }
            })
            .await;
    });
    if tokio::time::timeout(Duration::from_millis(750), lookups)
        .await
        .is_err()
    {
        tracing::debug!("Profile lookup timed out, using fallback names");
    }
}

fn to_inline_result(message: StoredMessage, user: Option<&User>) -> Option<InlineQueryResult> {
    let url = message.message_url.as_deref()?.parse().ok()?;

    let id = format!("{}_{}", message.chat_id, message.message_id);

    let author = match user {
        Some(user) => {
            let name = user.full_name();

            match &user.username {
                Some(username) => format!("{name} (@{username})"),
                None => name,
            }
        }
        None => format!("User {}", message.user_id),
    };

    let content_type = match message.content_type {
        ContentType::Text => "Text",
        ContentType::Photo => "Photo",
        ContentType::Video => "Video",
        ContentType::VideoNote => "Video note",
        ContentType::Document => "Document",
        ContentType::Audio => "Audio",
        ContentType::Gif | ContentType::Mpeg4Gif => "GIF",
    };

    let title = format!("{author} · {content_type}");

    let preview: String = message
        .text
        .as_deref()
        .unwrap_or_default()
        .chars()
        .take(150)
        .collect();

    let description = format!(
        "{}\n{}",
        preview,
        message.created_at.format("%d.%m.%Y %H:%M"),
    );

    let keyboard =
        InlineKeyboardMarkup::new([[InlineKeyboardButton::url("Go to the message", url)]]);

    let content = InputMessageContent::Text(InputMessageContentText::new(author));

    let file_id = message.file_id.map(FileId);

    let result = match (message.content_type, file_id) {
        (ContentType::Photo, Some(file_id)) => InlineQueryResultCachedPhoto::new(id, file_id)
            .title(title)
            .description(description)
            .input_message_content(content)
            .reply_markup(keyboard)
            .into(),

        (ContentType::Video, Some(file_id)) => {
            InlineQueryResultCachedVideo::new(id, file_id, title)
                .description(description)
                .input_message_content(content)
                .reply_markup(keyboard)
                .into()
        }

        (ContentType::Gif, Some(file_id)) => InlineQueryResultCachedGif::new(id, file_id)
            .title(title)
            .input_message_content(content)
            .reply_markup(keyboard)
            .into(),

        (ContentType::Mpeg4Gif, Some(file_id)) => InlineQueryResultCachedMpeg4Gif::new(id, file_id)
            .title(title)
            .input_message_content(content)
            .reply_markup(keyboard)
            .into(),

        _ => InlineQueryResultArticle::new(id, title, content)
            .description(description)
            .reply_markup(keyboard)
            .into(),
    };

    Some(result)
}

pub async fn handle_inline(bot: Bot, q: InlineQuery, state: Arc<BotState>) -> Result<()> {
    let started = Instant::now();
    let query = q.query.trim();

    if query.is_empty() {
        bot.answer_inline_query(q.id, Vec::new())
            .cache_time(0)
            .is_personal(true)
            .await?;

        return Ok(());
    }

    let authorized = match bot.get_chat_member(ChatId(state.chat_id), q.from.id).await {
        Ok(member) => member.is_present(),
        Err(_) => {
            tracing::warn!("Could not verify membership, denying search");
            false
        }
    };

    if !authorized {
        bot.answer_inline_query(q.id, Vec::new())
            .cache_time(0)
            .is_personal(true)
            .await?;

        return Ok(());
    }

    let offset = q.offset.parse::<u64>().unwrap_or_default();

    let embedding = state.embedder.embed(query).await?;

    let mut hits = state
        .vector_store
        .search(embedding, state.chat_id, PAGE_SIZE + 1, offset)
        .await?;

    let next_offset = if hits.len() > PAGE_SIZE as usize {
        hits.pop();
        offset.saturating_add(PAGE_SIZE).to_string()
    } else {
        String::new()
    };

    fetch_profiles(&bot, &state, &hits).await;

    let mut results = Vec::with_capacity(hits.len());
    for hit in hits {
        let user = state.profiles.get(&UserId(hit.user_id)).await;
        if let Some(result) = to_inline_result(hit, user.as_ref()) {
            results.push(result);
        }
    }

    let count = results.len();
    bot.answer_inline_query(q.id, results)
        .next_offset(next_offset)
        .cache_time(0)
        .is_personal(true)
        .await?;

    tracing::debug!(
        query_bytes = query.len(),
        offset,
        count,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "Answered inline query"
    );
    Ok(())
}
