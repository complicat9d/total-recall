mod consents;
mod messages;
mod vector_store;

pub use consents::{Consents, Permit};
pub use messages::Messages;
pub use vector_store::VectorStore;

const MESSAGES: &str = "messages";
const CONSENTS: &str = "consents";
const PAGE: usize = 50;
