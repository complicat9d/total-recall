use super::base::{DENSE, VectorStoreModel};
use crate::{
    embedding::model::{DIM, Embedder},
    models::message::Message,
    search::Search,
};
use anyhow::Result;
use qdrant_client::{
    Payload, Qdrant,
    qdrant::{
        Condition, CreateCollectionBuilder, CreateFieldIndexCollectionBuilder, DeletePointsBuilder,
        Direction, Distance, FieldType, Filter, Fusion, MultiVectorComparator,
        MultiVectorConfigBuilder, OrderByBuilder, PayloadExcludeSelector, PointsIdsList,
        PrefetchQueryBuilder, Query, QueryPointsBuilder, Range, TextIndexParamsBuilder,
        TextQueryBuilder, TokenizerType, UpsertPointsBuilder, VectorParamsBuilder,
        VectorsConfigBuilder,
    },
};

const COLLECTION: &str = "messages";
const TEXT: &str = "search_text";
const PAGE: usize = 50;

pub struct VectorStore {
    client: Qdrant,
}

impl VectorStore {
    pub async fn new(url: &str, api_key: &str) -> Result<Self> {
        let client = Qdrant::from_url(url)
            .api_key(api_key)
            .check_connection()
            .build()?;
        if !client.collection_exists(COLLECTION).await? {
            let mut vectors = VectorsConfigBuilder::default();
            vectors.add_named_vector_params(
                DENSE,
                VectorParamsBuilder::new(DIM as u64, Distance::Cosine).multivector_config(
                    MultiVectorConfigBuilder::new(MultiVectorComparator::MaxSim),
                ),
            );
            client
                .create_collection(CreateCollectionBuilder::new(COLLECTION).vectors_config(vectors))
                .await?;
        }

        let schema = client
            .collection_info(COLLECTION)
            .await?
            .result
            .unwrap_or_default()
            .payload_schema;
        for (field, kind) in [
            ("chat_id", FieldType::Integer),
            ("message_id", FieldType::Integer),
            ("username", FieldType::Keyword),
            ("content_type", FieldType::Keyword),
            (TEXT, FieldType::Text),
        ] {
            if schema.contains_key(field) {
                continue;
            }
            let mut index = CreateFieldIndexCollectionBuilder::new(COLLECTION, field, kind);
            if field == TEXT {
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

    pub async fn load_consents(&self) -> Result<super::consents::Consents> {
        super::consents::Consents::load(self.client.clone()).await
    }

    pub async fn index(&self, embedder: &Embedder, message: &Message) -> Result<()> {
        let passages = message.passages();
        let mut vectors = Vec::new();
        for passage in &passages {
            vectors.extend(embedder.encode_chunks(passage, 4).await?);
        }
        let point = message.to_point(vectors, passages.join("\n"))?;
        self.client
            .upsert_points(UpsertPointsBuilder::new(COLLECTION, vec![point]).wait(true))
            .await?;
        Ok(())
    }

    pub async fn remove(&self, chat_id: i64, message_id: i32) -> Result<()> {
        let id = super::message::point_id(chat_id, message_id);
        self.client
            .delete_points(
                DeletePointsBuilder::new(COLLECTION)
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
        q: &Search,
        chat_id: i64,
        embedder: &Embedder,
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

        let request = QueryPointsBuilder::new(COLLECTION)
            .limit(PAGE as u64 + 1)
            .with_payload(PayloadExcludeSelector::from(vec![TEXT.to_string()]))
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
            let embedding = embedder.embed(&q.text).await?;
            let filter = Filter::must(must);
            let prefetch = || {
                PrefetchQueryBuilder::default()
                    .filter(filter.clone())
                    .limit((offset + PAGE as u64 + 1).max(200))
            };
            request
                .add_prefetch(prefetch().using(DENSE).query(vec![embedding]))
                .add_prefetch(
                    prefetch()
                        .using(TEXT)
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
