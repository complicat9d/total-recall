use teloxide::{
    prelude::*,
    types::{InlineKeyboardButton, InlineKeyboardMarkup, Me},
    utils::command::BotCommands,
};

const REPO: &str = "https://github.com/complicat9d/total-recall";

#[derive(BotCommands, Clone)]
#[command(rename_rule = "lowercase")]
pub enum Command {
    Start,
}

pub async fn handle_start(
    bot: Bot,
    msg: Message,
    me: Me,
    Command::Start: Command,
) -> anyhow::Result<()> {
    let welcome = format!(
        "Добро пожаловать в Total Recall!\n\n\
        Опишите, что вы помните, и я помогу найти сообщения, фотографии, видео и документы. \
        Поиск доступен только участникам индексируемой группы.\n\n\
        Введите {} в поле сообщения и через пробел укажите поисковый запрос.\n\n\
        Пример поиска по автору и типу сообщения\n{} from:foo type:video bar\n\n\
        Можно указать только фильтры или ввести обычный запрос, например «билеты на поезд».\n\n\
        При выборе результата ссылка на сообщение появится в текущем чате. \
        Если хотите сохранить приватность, воспользуйтесь поиском в личном чате с ботом.\n\n\
        Нажмите «Перейти к сообщению», чтобы открыть оригинал.",
        me.mention(),
        me.mention()
    );
    let button = InlineKeyboardButton::url("View on GitHub", REPO.parse()?);
    bot.send_message(msg.chat.id, welcome)
        .reply_markup(InlineKeyboardMarkup::new([[button]]))
        .await?;
    tracing::debug!("Sent welcome message");
    Ok(())
}
