use std::{collections::HashSet, sync::Arc};

use anyhow::Result;
use qdrant_client::qdrant::ScrollPoints;
use teloxide::{
    prelude::*,
    types::{
        FileId, InlineKeyboardButton, InlineKeyboardMarkup, InlineQueryResult,
        InlineQueryResultArticle, InlineQueryResultCachedGif, InlineQueryResultCachedMpeg4Gif,
        InlineQueryResultCachedPhoto, InlineQueryResultCachedVideo, InputMessageContent,
        InputMessageContentText, User, UserId,
    },
};
use tokio::task::JoinSet;

use crate::models::message::ContentType;
use crate::state::BotState;
use crate::storage::vector_store::SearchResult;

const CHAT_ID: i64 = -1003254448131;

async fn fetch_profiles(bot: &Bot, state: &BotState, hits: &[SearchResult]) {
    let missing: HashSet<UserId> = {
        let profiles = state.profiles.read().await;

        hits.iter()
            .map(|hit| UserId(hit.message.user_id))
            .filter(|id| !profiles.contains_key(id))
            .collect()
    };

    let mut tasks = JoinSet::new();

    for user_id in missing {
        let bot = bot.clone();

        tasks.spawn(async move {
            bot.get_chat_member(ChatId(CHAT_ID), user_id)
                .await
                .map(|member| member.user)
        });
    }

    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(Ok(user)) => {
                state.profiles.write().await.insert(user.id, user);
            }
            Ok(Err(err)) => {
                eprintln!("Failed to fetch profile: {err}");
            }
            Err(err) => {
                eprintln!("Profile task failed: {err}");
            }
        }
    }
}

fn to_inline_result(hit: SearchResult, user: Option<&User>) -> Option<InlineQueryResult> {
    let message = hit.message;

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
    let query = q.query.trim();

    if query.is_empty() {
        bot.answer_inline_query(q.id, Vec::new())
            .cache_time(0)
            .is_personal(true)
            .await?;

        return Ok(());
    }
    dbg!(
        "Collection contents: {:#?}",
        state
            .vector_store
            .client
            .scroll(ScrollPoints {
                collection_name: state.vector_store.collection.clone(),
                ..Default::default()
            })
            .await?
    );

    let authorized = bot
        .get_chat_member(ChatId(CHAT_ID), q.from.id)
        .await
        .is_ok_and(|member| member.is_present());

    if !authorized {
        bot.answer_inline_query(q.id, Vec::new())
            .cache_time(0)
            .is_personal(true)
            .await?;

        return Ok(());
    }

    let embedding = state.embedder.embed(query).await?;

    let hits = state.vector_store.search(embedding, CHAT_ID, 20).await?;

    fetch_profiles(&bot, &state, &hits).await;

    let results: Vec<InlineQueryResult> = {
        let profiles = state.profiles.read().await;

        hits.into_iter()
            .filter_map(|hit| {
                let user = profiles.get(&UserId(hit.message.user_id));

                to_inline_result(hit, user)
            })
            .collect()
    };

    bot.answer_inline_query(q.id, results)
        .cache_time(0)
        .is_personal(true)
        .await?;

    Ok(())
}
