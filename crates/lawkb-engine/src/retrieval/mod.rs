pub mod embedding;
mod lancedb;

pub use embedding::{EmbeddingModel, LocalHashEmbedding};

pub(crate) use lancedb::{build_table, hybrid_search};
