use std::{sync::Arc, time::Instant};

use anyhow::Result;
use teloxide::{
    prelude::*,
    types::{
        FileId, InlineKeyboardButton, InlineKeyboardMarkup, InlineQueryResult,
        InlineQueryResultArticle, InlineQueryResultCachedGif, InlineQueryResultCachedMpeg4Gif,
        InlineQueryResultCachedPhoto, InlineQueryResultCachedVideo, InputMessageContent,
        InputMessageContentText, ParseMode, User, UserId,
    },
    utils::markdown,
};

use crate::{
    models::message::{ContentType, Message as StoredMessage},
    search::SearchQuery,
    telegram::BotState,
};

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

    let preview: String = message.passages().join(" · ").chars().take(150).collect();

    let description = format!(
        "{}\n{}",
        preview,
        message.created_at.format("%d.%m.%Y %H:%M"),
    );

    let keyboard =
        InlineKeyboardMarkup::new([[InlineKeyboardButton::url("Перейти к сообщению", url)]]);

    let content = InputMessageContent::Text(
        InputMessageContentText::new(markdown::bold(&markdown::escape(&author)))
            .parse_mode(ParseMode::MarkdownV2),
    );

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
    let input = q.query.trim();

    let Some(query) = SearchQuery::parse(input) else {
        bot.answer_inline_query(q.id, Vec::new())
            .cache_time(0)
            .is_personal(true)
            .await?;

        return Ok(());
    };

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

    let (hits, next_offset) = state
        .search
        .execute(&query, state.chat_id, &q.offset)
        .await?;

    state.fetch_profiles(&bot, &hits).await;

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
        query_bytes = input.len(),
        filters_only = query.text.is_empty(),
        count,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "Answered inline query"
    );
    Ok(())
}
