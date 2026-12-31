use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use futures::TryStreamExt;
use lance_index::scalar::FullTextSearchQuery;
use lancedb::DistanceType;
use lancedb::arrow::arrow_array::types::Float32Type;
use lancedb::arrow::arrow_array::{FixedSizeListArray, Float32Array, RecordBatch, StringArray};
use lancedb::arrow::arrow_schema::{DataType, Field, Schema};
use lancedb::connect;
use lancedb::index::Index;
use lancedb::index::scalar::FtsIndexBuilder;
use lancedb::query::{ExecutableQuery, QueryBase, QueryExecutionOptions};
use lancedb::rerankers::rrf::RRFReranker;

use super::embedding::EmbeddingModel;
use crate::model::{BlockRevisionId, KbError, Result, StoredBlock};

pub(crate) struct BuiltTable {
    pub table_name: String,
    pub version: u64,
    pub item_count: usize,
}

pub(crate) struct RawHit {
    pub block_id: BlockRevisionId,
    pub lexical_rank: Option<usize>,
    pub dense_rank: Option<usize>,
    pub dense_similarity: Option<f64>,
    pub fused_score: Option<f64>,
}

pub(crate) struct HybridHits {
    pub hits: Vec<RawHit>,
    pub dense_anchor_similarity: Option<f64>,
}

struct DenseCandidate {
    rank: usize,
    similarity: Option<f64>,
}

pub(crate) struct TableProbe {
    pub version: u64,
    pub item_count: usize,
    pub columns_valid: bool,
}

pub(crate) async fn probe_table(index_root: &Path, table_name: &str) -> Result<Option<TableProbe>> {
    let db = connect_index(index_root).await?;
    let names = db.table_names().execute().await.map_err(retrieval)?;
    if !names.iter().any(|name| name == table_name) {
        return Ok(None);
    }
    let table = db
        .open_table(table_name)
        .execute()
        .await
        .map_err(retrieval)?;
    let version = table.version().await.map_err(retrieval)?;
    let item_count = table.count_rows(None).await.map_err(retrieval)?;
    let schema = table.schema().await.map_err(retrieval)?;
    let columns_valid = [
        "id",
        "version_id",
        "source_kind",
        "source_id",
        "jurisdiction",
        "tags",
        "title",
        "text",
        "vector",
    ]
    .iter()
    .all(|required| schema.field_with_name(required).is_ok());
    Ok(Some(TableProbe {
        version,
        item_count,
        columns_valid,
    }))
}

pub(crate) async fn drop_table_if_exists(index_root: &Path, table_name: &str) -> Result<bool> {
    let db = connect_index(index_root).await?;
    let names = db.table_names().execute().await.map_err(retrieval)?;
    if !names.iter().any(|name| name == table_name) {
        return Ok(false);
    }
    db.drop_table(table_name, &[]).await.map_err(retrieval)?;
    Ok(true)
}

// Lance's direct writer persists through MoveFileExW without the verbatim
// prefix. Its local ObjectStore writer uses the same files without that path.
// Leave UNC and short paths on their existing provider.
#[cfg(windows)]
fn long_drive_uri(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Prefix;

    // Allow room below the database for table names, index UUIDs and fragments.
    const FILE_SUFFIX_BUDGET: usize = 144;
    if path.as_os_str().encode_wide().count() + FILE_SUFFIX_BUDGET < 260 {
        return None;
    }
    match path.components().next()? {
        std::path::Component::Prefix(prefix)
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) => {}
        _ => return None,
    }
    let url = url::Url::from_file_path(path).ok()?;
    Some(format!(
        "file-object-store://{}",
        &url[url::Position::BeforePath..]
    ))
}

async fn connect_index(index_root: &Path) -> Result<lancedb::Connection> {
    let db_path = index_root.join("lancedb");
    let uri = db_path.to_str().ok_or_else(|| {
        KbError::Storage(format!(
            "index path is not valid UTF-8: {}",
            db_path.display()
        ))
    })?;
    #[cfg(windows)]
    if let Some(local) = long_drive_uri(&db_path) {
        return connect(&local).execute().await.map_err(retrieval);
    }
    connect(uri).execute().await.map_err(retrieval)
}

pub(crate) async fn build_table(
    index_root: &Path,
    table_name: &str,
    blocks: &[StoredBlock],
    model: &dyn EmbeddingModel,
) -> Result<BuiltTable> {
    if blocks.is_empty() {
        return Err(KbError::RetrievalUnavailable(
            "cannot publish an empty retrieval generation".into(),
        ));
    }
    let dimension = model.dimension();
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Utf8, false),
        Field::new("version_id", DataType::Utf8, false),
        Field::new("source_kind", DataType::Utf8, false),
        Field::new("source_id", DataType::Utf8, false),
        Field::new("jurisdiction", DataType::Utf8, false),
        Field::new("tags", DataType::Utf8, false),
        Field::new("title", DataType::Utf8, false),
        Field::new("text", DataType::Utf8, false),
        Field::new(
            "vector",
            DataType::FixedSizeList(
                Arc::new(Field::new("item", DataType::Float32, true)),
                i32::try_from(dimension)
                    .map_err(|_| KbError::InvalidInput("embedding dimension too large".into()))?,
            ),
            false,
        ),
    ]));
    let ids = StringArray::from_iter_values(blocks.iter().map(|block| block.block_id.to_string()));
    let version_ids =
        StringArray::from_iter_values(blocks.iter().map(|block| block.version_id.to_string()));
    let source_kinds =
        StringArray::from_iter_values(blocks.iter().map(|block| block.source_kind.as_str()));
    let source_ids =
        StringArray::from_iter_values(blocks.iter().map(|block| block.source_id.as_str()));
    let jurisdictions = StringArray::from_iter_values(
        blocks
            .iter()
            .map(|block| block.jurisdiction.as_deref().unwrap_or("")),
    );
    let tag_columns = blocks
        .iter()
        .map(|block| {
            if block.tags.is_empty() {
                String::new()
            } else {
                format!("|{}|", block.tags.join("|"))
            }
        })
        .collect::<Vec<_>>();
    let tags = StringArray::from_iter_values(tag_columns.iter().map(String::as_str));
    let titles = StringArray::from_iter_values(blocks.iter().map(|block| block.title.as_str()));
    let texts = StringArray::from_iter_values(blocks.iter().map(|block| block.text.as_str()));
    let embedding_inputs = blocks
        .iter()
        .map(|block| format!("{}\n{}", block.title, block.text))
        .collect::<Vec<_>>();
    let embedding_vectors = model
        .try_embed_batch(&embedding_inputs)
        .map_err(|error| KbError::EmbeddingUnavailable(error.to_string()))?;
    if embedding_vectors.len() != blocks.len() {
        return Err(KbError::EmbeddingUnavailable(format!(
            "model returned {} vectors for {} passages",
            embedding_vectors.len(),
            blocks.len()
        )));
    }
    for vector in &embedding_vectors {
        if vector.len() != dimension {
            return Err(KbError::EmbeddingUnavailable(format!(
                "model returned {} dimensions, expected {dimension}",
                vector.len()
            )));
        }
    }
    let vectors = FixedSizeListArray::from_iter_primitive::<Float32Type, _, _>(
        embedding_vectors
            .into_iter()
            .map(|vector| Some(vector.into_iter().map(Some))),
        i32::try_from(dimension)
            .map_err(|_| KbError::InvalidInput("embedding dimension too large".into()))?,
    );
    let batch = RecordBatch::try_new(
        schema,
        vec![
            Arc::new(ids),
            Arc::new(version_ids),
            Arc::new(source_kinds),
            Arc::new(source_ids),
            Arc::new(jurisdictions),
            Arc::new(tags),
            Arc::new(titles),
            Arc::new(texts),
            Arc::new(vectors),
        ],
    )
    .map_err(retrieval)?;

    let db = connect_index(index_root).await?;
    let table = db
        .create_table(table_name, batch)
        .execute()
        .await
        .map_err(retrieval)?;
    let tokenizer = FtsIndexBuilder::default().base_tokenizer("ngram".to_string());
    table
        .create_index(&["text"], Index::FTS(tokenizer))
        .execute()
        .await
        .map_err(retrieval)?;
    let version = table.version().await.map_err(retrieval)?;
    Ok(BuiltTable {
        table_name: table_name.to_owned(),
        version,
        item_count: blocks.len(),
    })
}

pub(crate) async fn hybrid_search(
    index_root: &Path,
    table_name: &str,
    table_version: u64,
    query: &str,
    limit: usize,
    model: &dyn EmbeddingModel,
    filter: Option<&str>,
) -> Result<HybridHits> {
    let db = connect_index(index_root).await?;
    let table = db
        .open_table(table_name)
        .execute()
        .await
        .map_err(retrieval)?;
    table.checkout(table_version).await.map_err(retrieval)?;

    let candidate_limit = limit.max(20);
    let query_vector = model
        .try_embed(query)
        .map_err(|error| KbError::EmbeddingUnavailable(error.to_string()))?;
    let full_text = FullTextSearchQuery::new(expand_lexical_query(query));

    let mut fts_query = table.query();
    if let Some(filter) = filter {
        fts_query = fts_query.only_if(filter);
    }
    let fts_batches = fts_query
        .full_text_search(full_text.clone())
        .limit(candidate_limit)
        .execute()
        .await
        .map_err(retrieval)?
        .try_collect::<Vec<_>>()
        .await
        .map_err(retrieval)?;
    let lexical_map = ids_to_ranks(&fts_batches)?;

    let mut vector_query = table.query();
    if let Some(filter) = filter {
        vector_query = vector_query.only_if(filter);
    }
    let vector_batches = vector_query
        .nearest_to(query_vector.as_slice())
        .map_err(retrieval)?
        .distance_type(DistanceType::Cosine)
        .limit(candidate_limit)
        .execute()
        .await
        .map_err(retrieval)?
        .try_collect::<Vec<_>>()
        .await
        .map_err(retrieval)?;
    let dense_map = dense_candidates(&vector_batches)?;
    let dense_anchor_similarity = dense_map
        .values()
        .find(|candidate| candidate.rank == 1)
        .and_then(|candidate| candidate.similarity);

    let mut hybrid_query = table.query();
    if let Some(filter) = filter {
        hybrid_query = hybrid_query.only_if(filter);
    }
    let hybrid_batches = hybrid_query
        .full_text_search(full_text)
        .nearest_to(query_vector.as_slice())
        .map_err(retrieval)?
        .distance_type(DistanceType::Cosine)
        .rerank(Arc::new(RRFReranker::default()))
        .limit(candidate_limit)
        .execute_hybrid(QueryExecutionOptions::default())
        .await
        .map_err(retrieval)?
        .try_collect::<Vec<_>>()
        .await
        .map_err(retrieval)?;

    let mut hits = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (position, batch) in hybrid_batches.iter().enumerate() {
        // A filtered Lance query may return a zero-row, zero-column batch.
        // There is no ID to decode; nonempty batches must still validate their ID column.
        if batch.num_rows() == 0 {
            continue;
        }
        let ids = string_column(batch, "id")?;
        let scores = batch
            .column_by_name("_relevance_score")
            .and_then(|column| column.as_any().downcast_ref::<Float32Array>());
        for row in 0..batch.num_rows() {
            let block_id = ids.value(row).parse::<BlockRevisionId>().map_err(|error| {
                KbError::RetrievalUnavailable(format!("invalid block id in index: {error}"))
            })?;
            if !seen.insert(block_id) {
                continue;
            }
            let dense = dense_map.get(&block_id);
            hits.push(RawHit {
                block_id,
                lexical_rank: lexical_map.get(&block_id).copied(),
                dense_rank: dense.map(|candidate| candidate.rank),
                dense_similarity: dense.and_then(|candidate| candidate.similarity),
                fused_score: Some(scores.map_or_else(
                    || {
                        let rank = u32::try_from(position).map_or(f64::from(u32::MAX), f64::from);
                        1.0 / (61.0 + rank)
                    },
                    |values| f64::from(values.value(row)),
                )),
            });
            if hits.len() >= limit {
                break;
            }
        }
        if hits.len() >= limit {
            break;
        }
    }
    hits.sort_by(|left, right| {
        right
            .fused_score
            .unwrap_or_default()
            .total_cmp(&left.fused_score.unwrap_or_default())
            .then_with(|| left.block_id.cmp(&right.block_id))
    });
    hits.truncate(limit);
    Ok(HybridHits {
        hits,
        dense_anchor_similarity,
    })
}

pub(crate) async fn lexical_search(
    index_root: &Path,
    table_name: &str,
    table_version: u64,
    query: &str,
    limit: usize,
    filter: Option<&str>,
) -> Result<Vec<RawHit>> {
    let db = connect_index(index_root).await?;
    let table = db
        .open_table(table_name)
        .execute()
        .await
        .map_err(retrieval)?;
    table.checkout(table_version).await.map_err(retrieval)?;
    let candidate_limit = limit.max(20);
    let mut query_builder = table.query();
    if let Some(filter) = filter {
        query_builder = query_builder.only_if(filter);
    }
    let batches = query_builder
        .full_text_search(FullTextSearchQuery::new(expand_lexical_query(query)))
        .limit(candidate_limit)
        .execute()
        .await
        .map_err(retrieval)?
        .try_collect::<Vec<_>>()
        .await
        .map_err(retrieval)?;
    let mut hits = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for batch in &batches {
        // A filtered Lance query may return a zero-row, zero-column batch.
        // There is no ID to decode; nonempty batches must still validate their ID column.
        if batch.num_rows() == 0 {
            continue;
        }
        let ids = string_column(batch, "id")?;
        for row in 0..batch.num_rows() {
            let block_id = ids.value(row).parse::<BlockRevisionId>().map_err(|error| {
                KbError::RetrievalUnavailable(format!("invalid block id in index: {error}"))
            })?;
            if seen.insert(block_id) {
                hits.push(RawHit {
                    block_id,
                    lexical_rank: Some(hits.len() + 1),
                    dense_rank: None,
                    dense_similarity: None,
                    fused_score: None,
                });
                if hits.len() >= limit {
                    return Ok(hits);
                }
            }
        }
    }
    Ok(hits)
}

/// Adds established full forms of common Chinese legal abbreviations to the
/// lexical branch only. The original wording remains first, and dense query
/// embedding is unchanged.
pub(crate) fn expand_lexical_query(query: &str) -> String {
    const ALIASES: &[(&str, &str)] = &[
        ("电商", "电子商务"),
        ("消法", "消费者权益保护法"),
        ("个保法", "个人信息保护法"),
        ("数安法", "数据安全法"),
        ("网安法", "网络安全法"),
        ("兴趣推荐", "兴趣爱好 消费习惯"),
        ("非个性化选项", "不针对其个人特征的选项"),
        ("哪些情形", "有下列情形之一"),
        ("哪些情况", "有下列情形之一"),
        ("何种情形", "有下列情形之一"),
        ("哪些行为", "有下列行为之一"),
    ];
    let mut expanded = query.to_owned();
    for (short, full) in ALIASES {
        if query.contains(short) {
            expanded.push(' ');
            expanded.push_str(full);
        }
    }
    expanded
}

fn ids_to_ranks(batches: &[RecordBatch]) -> Result<HashMap<BlockRevisionId, usize>> {
    let mut ranks = HashMap::new();
    let mut next_rank = 1;
    for batch in batches {
        // A filtered Lance query may return a zero-row, zero-column batch.
        // There is no ID to decode; nonempty batches must still validate their ID column.
        if batch.num_rows() == 0 {
            continue;
        }
        let ids = string_column(batch, "id")?;
        for row in 0..batch.num_rows() {
            let block_id = ids.value(row).parse::<BlockRevisionId>().map_err(|error| {
                KbError::RetrievalUnavailable(format!("invalid block id in index: {error}"))
            })?;
            ranks.entry(block_id).or_insert_with(|| {
                let rank = next_rank;
                next_rank += 1;
                rank
            });
        }
    }
    Ok(ranks)
}

fn dense_candidates(batches: &[RecordBatch]) -> Result<HashMap<BlockRevisionId, DenseCandidate>> {
    let mut candidates = HashMap::new();
    let mut next_rank = 1;
    for batch in batches {
        // A filtered Lance query may return a zero-row, zero-column batch.
        // There is no ID to decode; nonempty batches must still validate their ID column.
        if batch.num_rows() == 0 {
            continue;
        }
        let ids = string_column(batch, "id")?;
        let distances = batch
            .column_by_name("_distance")
            .and_then(|column| column.as_any().downcast_ref::<Float32Array>());
        for row in 0..batch.num_rows() {
            let block_id = ids.value(row).parse::<BlockRevisionId>().map_err(|error| {
                KbError::RetrievalUnavailable(format!("invalid block id in index: {error}"))
            })?;
            let similarity = distances.and_then(|values| {
                let distance = f64::from(values.value(row));
                distance
                    .is_finite()
                    .then(|| (1.0 - distance).clamp(-1.0, 1.0))
            });
            candidates
                .entry(block_id)
                .or_insert_with(|| DenseCandidate {
                    rank: next_rank,
                    similarity,
                });
            next_rank += 1;
        }
    }
    Ok(candidates)
}

fn string_column<'a>(batch: &'a RecordBatch, name: &str) -> Result<&'a StringArray> {
    batch
        .column_by_name(name)
        .and_then(|column| column.as_any().downcast_ref::<StringArray>())
        .ok_or_else(|| KbError::RetrievalUnavailable(format!("index column {name} is missing")))
}

fn retrieval(error: impl std::fmt::Display) -> KbError {
    KbError::RetrievalUnavailable(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_query_batches_are_not_malformed_rows() {
        let empty = RecordBatch::new_empty(Arc::new(Schema::empty()));
        assert!(
            ids_to_ranks(std::slice::from_ref(&empty))
                .unwrap()
                .is_empty()
        );
        assert!(dense_candidates(&[empty]).unwrap().is_empty());
        let malformed = RecordBatch::try_new(
            Arc::new(Schema::new(vec![Field::new(
                "wrong",
                DataType::Utf8,
                false,
            )])),
            vec![Arc::new(StringArray::from(vec!["not an id"]))],
        )
        .unwrap();
        assert!(ids_to_ranks(std::slice::from_ref(&malformed)).is_err());
        assert!(dense_candidates(&[malformed]).is_err());
    }

    #[test]
    fn lexical_query_expansion_keeps_original_text_and_adds_legal_aliases() {
        let expanded = expand_lexical_query("电商按兴趣推荐商品并提供非个性化选项");
        assert!(expanded.starts_with("电商按兴趣推荐商品并提供非个性化选项 电子商务"));
        assert!(expanded.contains("兴趣爱好 消费习惯"));
        assert!(expanded.contains("不针对其个人特征的选项"));
        assert_eq!(
            expand_lexical_query("电商与数安法"),
            "电商与数安法 电子商务 数据安全法"
        );
        assert_eq!(expand_lexical_query("电子商务经营者"), "电子商务经营者");
    }

    #[test]
    fn ecommerce_recommendation_regression_covers_article18_statutory_terms() {
        let query = "电商按兴趣推荐商品时是否要给消费者非个性化选项";
        let expanded = expand_lexical_query(query);
        assert!(expanded.starts_with(query));
        for term in ["电子商务", "兴趣爱好", "消费习惯", "不针对其个人特征的选项"]
        {
            assert!(
                expanded.contains(term),
                "expanded query must retain article-18 lexical signal {term:?}"
            );
        }
    }

    #[test]
    fn enumeration_questions_expand_to_statutory_list_wording() {
        let situations = expand_lexical_query("哪些情形可以不予处罚");
        assert!(situations.starts_with("哪些情形可以不予处罚"));
        assert!(situations.contains("有下列情形之一"));
        let conduct = expand_lexical_query("哪些行为属于违法");
        assert!(conduct.contains("有下列行为之一"));
        assert_eq!(expand_lexical_query("普通合同问题"), "普通合同问题");
    }
}
