pub mod embedding;
pub mod embedding_manifest;
mod lancedb;

pub use embedding::{EmbeddingError, EmbeddingModel, LocalHashEmbedding};
pub use embedding_manifest::{
    EMBEDDING_MANIFEST_FILE, EMBEDDING_MANIFEST_VERSION, EmbeddingModelFile,
    EmbeddingModelManifest, EmbeddingPackError, VerifiedEmbeddingPack,
};

#[allow(unused_imports)]
pub(crate) use lancedb::TableProbe;
pub(crate) use lancedb::{
    build_table, drop_table_if_exists, hybrid_search, lexical_search, probe_table,
};
