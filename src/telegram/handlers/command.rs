use std::sync::Arc;

use teloxide::{
    prelude::*,
    types::{InlineKeyboardButton, InlineKeyboardMarkup, Me, ParseMode},
    utils::{command::BotCommands, markdown},
};

use crate::telegram::BotState;

const REPO: &str = "https://github.com/complicat9d/total-recall";

#[derive(BotCommands, Clone)]
#[command(rename_rule = "lowercase")]
pub enum Command {
    #[command(description = "Как работает поиск")]
    Start,
    #[command(description = "Команды, фильтры и примеры поиска")]
    Help,
    #[command(description = "Какие данные получает Google Gemini")]
    Terms,
    #[command(description = "Разрешить отправку моих медиа в Gemini")]
    Grant,
    #[command(description = "Отключить отправку моих медиа в Gemini")]
    Revoke,
}

fn welcome(mention: &str) -> String {
    format!(
        r"*Добро пожаловать в Total Recall\!*

Помните, о чём говорили в группе, но забыли точную фразу? Я ищу сообщения и файлы по словам и по смыслу\. Поиск доступен только участникам группы\.

*Попробуйте прямо здесь*
Скопируйте пример в поле сообщения и замените запрос своим\.
{}

Отправлять запрос не нужно\. Результаты появятся, пока вы печатаете\. Если выберете результат, в текущем чате появятся имя автора и кнопка «Перейти к сообщению»\. Чтобы искать приватно, откройте личный чат со мной\.

/help — фильтры и примеры
/terms — как работает распознавание медиа",
        markdown::code_inline(&format!("{mention} билеты на поезд"))
    )
}

fn help(mention: &str) -> String {
    format!(
        r"*Команды*
{}

*Фильтры поиска*
`from:alice` — имя пользователя без @
`type:photo` — тип сообщения

Доступные типы — `text`, `photo`, `video`, `video_note`, `audio`, `document`, `gif`\. Для фото, отправленного как файл, используйте `type:document`\.

Фильтры можно сочетать и ставить в любом месте запроса\. Пишите их без пробела после двоеточия\. Если оставить только фильтры, первыми появятся новые сообщения\.

*Примеры*
Все фото Алисы
{}

Видео с котом от Алисы
{}

Документы по теме отпуска
{}",
        markdown::escape(&Command::descriptions().to_string()),
        markdown::code_inline(&format!("{mention} from:alice type:photo")),
        markdown::code_inline(&format!("{mention} from:alice type:video кот")),
        markdown::code_inline(&format!("{mention} type:document отпуск")),
    )
}

const TERMS: &str = r"*Как обрабатываются ваши медиа*

*По умолчанию* я не отправляю ваши файлы в Google Gemini\. Текст сообщений, подписи, имена файлов и данные об авторе сохраняются на сервере бота для поиска\.

*Что получает Google*
После /grant я могу отправлять в Gemini фото, видео, видеосообщения, аудио, GIF и документы, которые вы публикуете, пересылаете или редактируете в группе\. Для аудио и видео я беру первые две минуты\. Старая переписка автоматически не обрабатывается\.

Gemini описывает содержимое, распознаёт текст и речь\. Я сохраняю результат для поиска по группе\. Участники могут увидеть эти сведения в результатах\. В описаниях возможны ошибки\. Если распознавание не удалось, я могу повторять отправку каждый день в 00:00 UTC, пока действует согласие\.

*Как отозвать согласие*
Отправьте /revoke в группе или в личном чате со мной\. Я прекращу отправку и отменю задания в очереди\. Уже отправленные данные отозвать нельзя\. Сохранённые описания остаются в поиске\.

*Конфиденциальность*
В зависимости от тарифа и региона Google может использовать данные для улучшения своих сервисов, а специалисты могут просматривать материалы\. Не отправляйте на распознавание личные или конфиденциальные данные\.

[Условия использования Gemini API](https://ai.google.dev/gemini-api/terms)";

pub async fn handle_command(
    bot: Bot,
    msg: Message,
    me: Me,
    state: Arc<BotState>,
    command: Command,
) -> anyhow::Result<()> {
    let text = match command {
        Command::Start => welcome(&me.mention()),
        Command::Help => help(&me.mention()),
        Command::Terms => TERMS.to_owned(),
        Command::Grant | Command::Revoke => {
            return set_consent(bot, msg, state, matches!(command, Command::Grant)).await;
        }
    };
    let mut reply = bot
        .send_message(msg.chat.id, text)
        .parse_mode(ParseMode::MarkdownV2);
    if matches!(command, Command::Start) {
        let button = InlineKeyboardButton::url("Исходный код на GitHub", REPO.parse()?);
        reply = reply.reply_markup(InlineKeyboardMarkup::new([[button]]));
    }
    reply.await?;
    Ok(())
}

async fn set_consent(
    bot: Bot,
    msg: Message,
    state: Arc<BotState>,
    grant: bool,
) -> anyhow::Result<()> {
    let Some(sender) = msg.from.as_ref() else {
        return Ok(());
    };
    if sender.is_bot
        || msg.sender_chat.is_some()
        || msg.forward_origin().is_some()
        || msg.via_bot.is_some()
        || (!msg.chat.is_private() && msg.chat.id.0 != state.chat_id)
    {
        return Ok(());
    }

    // A former member must still be able to withdraw consent privately.
    if msg.chat.is_private()
        && (grant || !state.consents.contains(sender.id.0).await)
        && !bot
            .get_chat_member(ChatId(state.chat_id), sender.id)
            .await
            .is_ok_and(|m| m.is_present())
    {
        bot.send_message(
            msg.chat.id,
            r"*Настройки не изменены*
Не удалось подтвердить участие в группе\.",
        )
        .parse_mode(ParseMode::MarkdownV2)
        .await?;
        return Ok(());
    }
    let result = state.consents.set(sender.id.0, grant).await;
    let reply = match (&result, grant) {
        (Ok(()), true) => {
            r"*Обработка медиа включена*
Теперь я могу отправлять ваши медиа из группы в Google Gemini\. Подробнее — /terms\. Отключить — /revoke\."
        }
        (Ok(()), false) => {
            r"*Обработка медиа отключена*
Я больше не отправляю ваши медиа в Gemini\. Сохранённые описания остаются в поиске\."
        }
        (Err(_), true) => {
            r"*Не удалось подтвердить сохранение согласия*
Повторите /grant\."
        }
        (Err(_), false) => {
            r"*Отправка приостановлена*
Не удалось сохранить отзыв согласия\. Повторите /revoke до перезапуска бота\."
        }
    };
    bot.send_message(msg.chat.id, reply)
        .parse_mode(ParseMode::MarkdownV2)
        .await?;
    result
}
