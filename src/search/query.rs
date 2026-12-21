#[derive(Default)]
pub struct SearchQuery {
    pub text: String,
    pub username: Option<String>,
    pub content_type: Option<String>,
}

impl SearchQuery {
    pub fn parse(input: &str) -> Option<Self> {
        let mut query = Self::default();
        for word in input.split_whitespace() {
            match word.split_once(':') {
                Some(("type", value)) => query.content_type = Some(value.to_ascii_lowercase()),
                Some(("from", value)) => query.username = Some(value.to_ascii_lowercase()),
                _ => {
                    if !query.text.is_empty() {
                        query.text.push(' ');
                    }
                    query.text.push_str(word);
                }
            }
        }
        (!input.trim().is_empty()).then_some(query)
    }
}
