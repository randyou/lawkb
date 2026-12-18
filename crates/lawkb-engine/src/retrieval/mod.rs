pub mod embedding;
mod lancedb;

pub use embedding::{EmbeddingError, EmbeddingModel, LocalHashEmbedding};

#[allow(unused_imports)]
pub(crate) use lancedb::TableProbe;
pub(crate) use lancedb::{
    build_table, drop_table_if_exists, hybrid_search, lexical_search, probe_table,
};
