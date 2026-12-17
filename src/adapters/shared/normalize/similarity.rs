//! Multiset Jaccard similarity over normalized token streams.
//!
//! A stream is reduced to its token counts once, so comparing it against many
//! others costs one merge of two sorted lists per comparison and no hashing.

use std::cmp::Ordering;
use std::collections::HashMap;

use super::NormalizedToken;

/// The token counts of one stream. Only multisets built by the same
/// [`token_multisets`] call share their token ids and can be compared.
pub struct TokenMultiset {
    len: usize,
    /// `(token id, occurrences)`, sorted by id.
    counts: Vec<(u32, usize)>,
}

/// Count the tokens of every stream, over one shared id space.
/// Operation: interning + run-length counting, no own calls.
pub fn token_multisets<'a>(
    streams: impl IntoIterator<Item = &'a [NormalizedToken]>,
) -> Vec<TokenMultiset> {
    let mut ids: HashMap<&NormalizedToken, u32> = HashMap::new();
    streams
        .into_iter()
        .map(|tokens| {
            let mut stream_ids: Vec<u32> = tokens
                .iter()
                .map(|t| {
                    let next = ids.len() as u32;
                    *ids.entry(t).or_insert(next)
                })
                .collect();
            stream_ids.sort_unstable();
            TokenMultiset {
                len: tokens.len(),
                counts: stream_ids
                    .chunk_by(|a, b| a == b)
                    .map(|run| (run[0], run.len()))
                    .collect(),
            }
        })
        .collect()
}

impl TokenMultiset {
    /// Length of the stream these counts were taken from.
    /// Trivial: field access.
    pub fn token_count(&self) -> usize {
        self.len
    }

    /// Upper bound on the similarity of two streams of these sizes: the
    /// intersection is at most the smaller one, the union at least the larger.
    /// Operation: arithmetic, no own calls.
    pub fn similarity_bound(&self, other: &Self) -> f64 {
        let (smaller, larger) = (self.len.min(other.len), self.len.max(other.len));
        if larger == 0 {
            1.0
        } else {
            smaller as f64 / larger as f64
        }
    }

    /// Multiset Jaccard similarity: 1.0 for the same tokens in any order, 0.0
    /// for disjoint streams.
    /// Operation: sorted merge + arithmetic, no own calls.
    pub fn jaccard(&self, other: &Self) -> f64 {
        let (mut i, mut j, mut intersection) = (0, 0, 0);
        while let (Some(a), Some(b)) = (self.counts.get(i), other.counts.get(j)) {
            match a.0.cmp(&b.0) {
                Ordering::Less => i += 1,
                Ordering::Greater => j += 1,
                Ordering::Equal => {
                    intersection += a.1.min(b.1);
                    i += 1;
                    j += 1;
                }
            }
        }
        let union = self.len + other.len - intersection;
        if union == 0 {
            1.0
        } else {
            intersection as f64 / union as f64
        }
    }
}
