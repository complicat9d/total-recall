use anyhow::{Context, Result};
use qdrant_client::{
    Payload, Qdrant,
    qdrant::{
        Condition, CreateFieldIndexCollectionBuilder, DeletePointsBuilder, Direction, Distance,
        FieldType, Filter, Fusion, GetPointsBuilder, MultiVectorComparator,
        MultiVectorConfigBuilder, NamedVectors, OrderByBuilder, PayloadExcludeSelector, PointId,
        PointStruct, PointsIdsList, PrefetchQueryBuilder, Query, QueryPointsBuilder, Range,
        ScrollPointsBuilder, TextIndexParamsBuilder, TextQueryBuilder, TokenizerType, UpdateMode,
        UpsertPointsBuilder, VectorParamsBuilder, VectorsConfigBuilder,
    },
};
use uuid::Uuid;

use super::{MESSAGES, PAGE};
use crate::{models::message::Message, search::SearchQuery};

fn point_id(chat_id: i64, message_id: i32) -> Uuid {
    let key = format!("telegram:{chat_id}:{message_id}");
    Uuid::new_v5(&Uuid::NAMESPACE_OID, key.as_bytes())
}

fn failed_conditions(chat_id: i64) -> Vec<Condition> {
    vec![
        Condition::matches("chat_id", chat_id),
        Condition::matches("has_error", true),
    ]
}

#[derive(Clone)]
pub struct Messages {
    client: Qdrant,
}

impl Messages {
    pub(super) fn vectors(dimension: usize) -> VectorsConfigBuilder {
        let mut vectors = VectorsConfigBuilder::default();
        vectors.add_named_vector_params(
            "semantic",
            VectorParamsBuilder::new(dimension as u64, Distance::Cosine)
                .multivector_config(MultiVectorConfigBuilder::new(MultiVectorComparator::MaxSim)),
        );
        vectors
    }

    pub(super) async fn new(client: Qdrant) -> Result<Self> {
        let schema = client
            .collection_info(MESSAGES)
            .await?
            .result
            .unwrap_or_default()
            .payload_schema;
        for (field, kind) in [
            ("chat_id", FieldType::Integer),
            ("has_error", FieldType::Bool),
            ("message_id", FieldType::Integer),
            ("username", FieldType::Keyword),
            ("content_type", FieldType::Keyword),
            ("search_text", FieldType::Text),
        ] {
            if schema.contains_key(field) {
                continue;
            }
            let mut index = CreateFieldIndexCollectionBuilder::new(MESSAGES, field, kind);
            if kind == FieldType::Text {
                index = index.field_index_params(
                    TextIndexParamsBuilder::new(TokenizerType::Word)
                        .lowercase(true)
                        .min_token_len(1)
                        .bm25_scoring()
                        .build(),
                );
            }
            client.create_field_index(index.wait(true)).await?;
        }
        Ok(Self { client })
    }

    pub async fn upsert(
        &self,
        message: &Message,
        embeddings: Vec<Vec<f32>>,
        search_text: String,
        retry: bool,
    ) -> Result<()> {
        let mut payload = Payload::try_from(serde_json::to_value(message)?)?;
        payload.insert("search_text", search_text);
        let mut vectors = NamedVectors::default();
        if !embeddings.is_empty() {
            vectors = vectors.add_vector("semantic", embeddings);
        }
        let id = point_id(message.chat_id, message.message_id);
        let point = PointStruct::new(id.to_string(), vectors, payload);
        let mut request = UpsertPointsBuilder::new(MESSAGES, vec![point]).wait(true);
        if retry {
            let mut conditions = failed_conditions(message.chat_id);
            for (field, value) in [
                ("file_id", message.file_id.clone()),
                ("text", message.text.clone()),
                (
                    "updated_at",
                    message
                        .updated_at
                        .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)),
                ),
            ] {
                conditions.push(match value {
                    Some(v) => Condition::matches(field, v),
                    None => Condition::is_empty(field),
                });
            }
            request = request
                .update_mode(UpdateMode::UpdateOnly)
                .update_filter(Filter::must(conditions));
        }
        self.client.upsert_points(request).await?;
        Ok(())
    }

    pub async fn failed_ids(
        &self,
        chat_id: i64,
        offset: Option<PointId>,
    ) -> Result<(Vec<PointId>, Option<PointId>)> {
        let mut request = ScrollPointsBuilder::new(MESSAGES)
            .filter(Filter::must(failed_conditions(chat_id)))
            .limit(PAGE as u32)
            .with_payload(false)
            .with_vectors(false);
        if let Some(offset) = offset {
            request = request.offset(offset);
        }
        let page = self.client.scroll(request).await?;
        Ok((
            page.result.into_iter().filter_map(|p| p.id).collect(),
            page.next_page_offset,
        ))
    }

    pub async fn failed_message(&self, chat_id: i64, id: PointId) -> Result<Option<Message>> {
        let request = GetPointsBuilder::new(MESSAGES, vec![id])
            .with_payload(true)
            .with_vectors(false);
        let Some(point) = self.client.get_points(request).await?.result.pop() else {
            return Ok(None);
        };
        let message = Payload::from(point.payload).deserialize::<Message>()?;
        if message.chat_id != chat_id || !message.has_error {
            return Ok(None);
        }
        anyhow::ensure!(
            point.id == Some(point_id(chat_id, message.message_id).to_string().into()),
            "Mismatched failed message ID"
        );
        Ok(Some(message))
    }

    pub async fn remove(&self, chat_id: i64, message_id: i32) -> Result<()> {
        let id = point_id(chat_id, message_id);
        self.client
            .delete_points(
                DeletePointsBuilder::new(MESSAGES)
                    .points(PointsIdsList {
                        ids: vec![id.to_string().into()],
                    })
                    .wait(true),
            )
            .await?;
        Ok(())
    }

    pub async fn search(
        &self,
        q: &SearchQuery,
        chat_id: i64,
        embedding: Option<Vec<f32>>,
        cursor: &str,
    ) -> Result<(Vec<Message>, String)> {
        let mut must = vec![Condition::matches("chat_id", chat_id)];
        if let Some(name) = &q.username {
            must.push(Condition::matches("username", name.clone()));
        }
        if let Some(kind) = &q.content_type {
            let types = match kind.as_str() {
                "gif" => vec!["gif".to_owned(), "mpeg4_gif".to_owned()],
                _ => vec![kind.clone()],
            };
            must.push(Condition::matches("content_type", types));
        }

        let request = QueryPointsBuilder::new(MESSAGES)
            .limit(PAGE as u64 + 1)
            .with_payload(PayloadExcludeSelector::from(vec![
                "search_text".to_string(),
            ]))
            .with_vectors(false);

        let offset = cursor.parse::<u32>().unwrap_or_default() as u64;
        let request = if q.text.is_empty() {
            if offset > 0 {
                must.push(Condition::range(
                    "message_id",
                    Range {
                        lt: Some(offset as f64),
                        ..Default::default()
                    },
                ));
            }
            request
                .filter(Filter::must(must))
                .query(Query::new_order_by(
                    OrderByBuilder::new("message_id").direction(Direction::Desc as i32),
                ))
        } else {
            let embedding = embedding.context("Text search requires a query vector")?;
            let filter = Filter::must(must);
            let prefetch = || {
                PrefetchQueryBuilder::default()
                    .filter(filter.clone())
                    .limit((offset + PAGE as u64 + 1).max(200))
            };
            request
                .add_prefetch(prefetch().using("semantic").query(vec![embedding]))
                .add_prefetch(
                    prefetch()
                        .using("search_text")
                        .query(Query::new_text(TextQueryBuilder::new(&q.text))),
                )
                .query(Query::new_fusion(Fusion::Rrf))
                .offset(offset)
        };

        let mut hits = self
            .client
            .query(request)
            .await?
            .result
            .into_iter()
            .map(|p| Payload::from(p.payload).deserialize::<Message>())
            .collect::<Result<Vec<_>, _>>()?;
        let next = if hits.len() <= PAGE {
            String::new()
        } else {
            hits.truncate(PAGE);
            if q.text.is_empty() {
                hits[PAGE - 1].message_id.to_string()
            } else {
                (offset + PAGE as u64).to_string()
            }
        };
        Ok((hits, next))
    }
}
