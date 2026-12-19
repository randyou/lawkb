use thiserror::Error;

/// Local embedding seam used by the hybrid `LanceDB` index.
///
/// A production model pack can implement this interface later without changing
/// the `LanceDB` adapter or `workspace` code.
pub trait EmbeddingModel {
    fn id(&self) -> &str;
    fn dimension(&self) -> usize;
    fn embed(&self, text: &str) -> Vec<f32>;

    /// Fallible query/index embedding seam.
    ///
    /// Simple deterministic models can keep implementing `embed`; production
    /// model packs override this method so callers can degrade explicitly.
    fn try_embed(&self, text: &str) -> Result<Vec<f32>, EmbeddingError> {
        Ok(self.embed(text))
    }

    /// Embeds index passages in the same order as the input.
    ///
    /// Production worker-backed models override this to send one batch across
    /// the worker boundary. Deterministic models keep this ordered fallback.
    fn try_embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbeddingError> {
        texts.iter().map(|text| self.try_embed(text)).collect()
    }

    /// Identifies the tokenizer or normalization policy used by the model.
    fn tokenizer_fingerprint(&self) -> String {
        "ngram-v1".into()
    }

    /// Returns the calibrated cosine-similarity threshold at which a dense-only
    /// hit is strong enough to count as answerable evidence.
    ///
    /// The default is fail-closed: models that have not been calibrated cannot
    /// turn a dense neighbour into answerable evidence on their own.
    fn dense_evidence_threshold(&self) -> Option<f64> {
        None
    }

    /// Stable embedding model id used to select an app evidence-policy
    /// threshold override. Adapters whose calibration does not expose a model
    /// id keep using the threshold returned above.
    fn evidence_policy_model_id(&self) -> Option<&str> {
        None
    }
}

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum EmbeddingError {
    #[error("{0}")]
    Unavailable(String),
}

/// Deterministic, fully offline baseline embedding.
///
/// This is intentionally simple: it hashes character n-grams into a signed
/// vector. It exercises the real dense/RRF pipeline without a model download,
/// but it is not a semantic replacement for the final multilingual model.
#[derive(Clone, Debug)]
pub struct LocalHashEmbedding {
    dimension: usize,
}

impl LocalHashEmbedding {
    pub const ID: &'static str = "local-hash-char-ngram-v1";

    /// Creates a deterministic hashing embedding of `dimension` buckets.
    ///
    /// # Panics
    ///
    /// Panics when `dimension` is zero.
    pub fn new(dimension: usize) -> Self {
        assert!(dimension > 0, "embedding dimension must be positive");
        Self { dimension }
    }
}

impl Default for LocalHashEmbedding {
    fn default() -> Self {
        Self::new(256)
    }
}

impl EmbeddingModel for LocalHashEmbedding {
    fn id(&self) -> &str {
        Self::ID
    }

    fn dimension(&self) -> usize {
        self.dimension
    }

    fn embed(&self, text: &str) -> Vec<f32> {
        let chars: Vec<char> = text
            .chars()
            .flat_map(char::to_lowercase)
            .filter(|character| !character.is_whitespace())
            .collect();
        let mut vector = vec![0.0_f32; self.dimension];
        for width in 1..=3 {
            for window in chars.windows(width) {
                let token: String = window.iter().collect();
                let hash = fnv1a(token.as_bytes());
                let index = usize::try_from(hash % self.dimension as u64)
                    .expect("modulo dimension always fits usize");
                let sign = if hash & (1_u64 << 63) == 0 { 1.0 } else { -1.0 };
                let width_weight = match width {
                    1 => 1.0,
                    2 => 0.5,
                    3 => 1.0 / 3.0,
                    _ => unreachable!("window width is bounded to 1..=3"),
                };
                vector[index] += sign * width_weight;
            }
        }
        normalize(&mut vector);
        vector
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn normalize(vector: &mut [f32]) {
    let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    if norm > 0.0 {
        for value in vector {
            *value /= norm;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedding_is_deterministic_normalized_and_dimensioned() {
        let model = LocalHashEmbedding::default();
        let first = model.embed("解除劳动合同");
        let second = model.embed("解除劳动合同");
        assert_eq!(first, second);
        assert_eq!(first.len(), 256);
        let norm = first.iter().map(|value| value * value).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 0.0001);
    }

    #[test]
    fn reordered_characters_share_many_ngram_buckets() {
        let model = LocalHashEmbedding::new(128);
        let first = model.embed("劳动合同解除");
        let second = model.embed("解除劳动合同");
        let similarity = first
            .iter()
            .zip(&second)
            .map(|(left, right)| left * right)
            .sum::<f32>();
        assert!(similarity > 0.25, "similarity was {similarity}");
    }

    #[test]
    fn batch_embedding_preserves_input_order() {
        let model = LocalHashEmbedding::default();
        let texts = vec!["劳动合同".to_owned(), "数据保护".to_owned()];
        let batch = model.try_embed_batch(&texts).unwrap();
        assert_eq!(batch.len(), texts.len());
        assert_eq!(batch[0], model.try_embed(&texts[0]).unwrap());
        assert_eq!(batch[1], model.try_embed(&texts[1]).unwrap());
        assert_eq!(model.tokenizer_fingerprint(), "ngram-v1");
    }
}
