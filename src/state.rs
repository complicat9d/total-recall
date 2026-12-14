use crate::{Embedder, VectorStore};

pub struct AppState {
    pub storage: VectorStore,
    pub embedder: Embedder,
}
