//! Full-text search: inverted index + BM25.
//!
//! **Index.** For every term, a postings list of `(doc, positions)` sorted by doc id. Positions
//! make phrase queries possible; the number of positions is the term frequency.
//!
//! **Ranking.** Okapi BM25 with `k1 = 1.2`, `b = 0.75`:
//! `score(d) = Σ_t idf(t) · tf·(k1+1) / (tf + k1·(1 − b + b·|d|/avgdl))`,
//! `idf(t) = ln(1 + (N − df + 0.5)/(df + 0.5))` (the non-negative variant used by Lucene).
//!
//! **Queries.** Terms are ANDed by default; `a OR b`; `-term` excludes; `"exact phrase"`.
//!
//! **Top-k.** A min-heap of size k: O(n log k) instead of sorting all n matches.

use serde::{Deserialize, Serialize};
use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};
use thiserror::Error;

/// Document id (index into the document table).
pub type DocId = u32;

const K1: f64 = 1.2;
const B: f64 = 0.75;

/// Splits text into lowercase alphanumeric tokens (Unicode-aware).
pub fn tokenize(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_lowercase)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
struct Posting {
    doc: DocId,
    positions: Vec<u32>,
}

/// Stored document metadata.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Doc {
    /// Caller-supplied name (e.g. a path).
    pub name: String,
    /// Token count.
    pub len: u32,
}

/// The index.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Index {
    docs: Vec<Doc>,
    postings: HashMap<String, Vec<Posting>>,
    total_len: u64,
}

/// A search hit.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// Document.
    pub doc: DocId,
    /// BM25 score (higher is better).
    pub score: f64,
}

/// Query syntax errors.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum QueryError {
    /// `"` without a closing quote.
    #[error("unterminated phrase")]
    Unterminated,
    /// Nothing positive to search for (e.g. only `-term`).
    #[error("query needs at least one term that isn't excluded")]
    Empty,
}

#[derive(Debug, Clone, PartialEq)]
enum Clause {
    Term(String),
    Phrase(Vec<String>),
}

/// Parsed query: groups are ORed; clauses within a group are ANDed.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    groups: Vec<Vec<Clause>>,
    excluded: Vec<String>,
}

impl Query {
    /// Parses `rust "borrow checker" -unsafe OR ownership`.
    ///
    /// # Errors
    /// [`QueryError`].
    pub fn parse(q: &str) -> Result<Self, QueryError> {
        let mut groups = vec![Vec::new()];
        let mut excluded = Vec::new();
        let mut rest = q.trim_start();
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix('"') {
                let end = after.find('"').ok_or(QueryError::Unterminated)?;
                let words: Vec<String> = tokenize(&after[..end]).collect();
                if !words.is_empty() {
                    groups
                        .last_mut()
                        .expect("never empty")
                        .push(Clause::Phrase(words));
                }
                rest = after[end + 1..].trim_start();
                continue;
            }
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let word = &rest[..end];
            rest = rest[end..].trim_start();
            if word == "OR" {
                groups.push(Vec::new());
            } else if let Some(neg) = word.strip_prefix('-') {
                excluded.extend(tokenize(neg));
            } else {
                groups
                    .last_mut()
                    .expect("never empty")
                    .extend(tokenize(word).map(Clause::Term));
            }
        }
        groups.retain(|g| !g.is_empty());
        if groups.is_empty() {
            return Err(QueryError::Empty);
        }
        Ok(Self { groups, excluded })
    }
}

/// Top-k entry ordered by score, ties broken by lower doc id first.
#[derive(Debug, PartialEq)]
struct Ranked(f64, DocId);
impl Eq for Ranked {}
impl PartialOrd for Ranked {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Ranked {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0
            .total_cmp(&other.0)
            .then_with(|| other.1.cmp(&self.1))
    }
}

impl Index {
    /// Adds a document; returns its id. O(tokens).
    pub fn add(&mut self, name: &str, text: &str) -> DocId {
        let id = DocId::try_from(self.docs.len()).expect("fewer than 2^32 documents");
        let mut terms: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        let mut len = 0u32;
        for (pos, tok) in tokenize(text).enumerate() {
            terms
                .entry(tok)
                .or_default()
                .push(u32::try_from(pos).unwrap_or(u32::MAX));
            len += 1;
        }
        for (term, positions) in terms {
            // Doc ids only grow, so pushing keeps every postings list sorted.
            self.postings
                .entry(term)
                .or_default()
                .push(Posting { doc: id, positions });
        }
        self.docs.push(Doc {
            name: name.to_owned(),
            len,
        });
        self.total_len += u64::from(len);
        id
    }

    /// Document metadata.
    #[must_use]
    pub fn doc(&self, id: DocId) -> Option<&Doc> {
        self.docs.get(id as usize)
    }

    /// Number of documents.
    #[must_use]
    pub fn len(&self) -> usize {
        self.docs.len()
    }

    /// True if no documents.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    /// Distinct terms.
    #[must_use]
    pub fn terms(&self) -> usize {
        self.postings.len()
    }

    fn idf(&self, df: usize) -> f64 {
        #[expect(clippy::cast_precision_loss, reason = "document counts far below 2^52")]
        let (n, df) = (self.docs.len() as f64, df as f64);
        (1.0 + (n - df + 0.5) / (df + 0.5)).ln()
    }

    fn bm25(&self, tf: usize, doc: DocId, idf: f64) -> f64 {
        #[expect(clippy::cast_precision_loss, reason = "lengths far below 2^52")]
        let avgdl = self.total_len as f64 / self.docs.len().max(1) as f64;
        #[expect(clippy::cast_precision_loss, reason = "term frequency")]
        let tf = tf as f64;
        let dl = f64::from(self.docs[doc as usize].len);
        idf * tf * (K1 + 1.0) / (tf + K1 * (1.0 - B + B * dl / avgdl.max(1.0)))
    }

    /// Docs containing `phrase` with their phrase frequency, via positional intersection.
    fn phrase_docs(&self, phrase: &[String]) -> HashMap<DocId, usize> {
        let lists: Option<Vec<&Vec<Posting>>> =
            phrase.iter().map(|t| self.postings.get(t)).collect();
        let Some(lists) = lists else {
            return HashMap::new();
        };
        let mut out = HashMap::new();
        // Iterate the first term's postings; look up the others by binary search (lists are sorted).
        for p0 in lists[0] {
            let others: Option<Vec<&Posting>> = lists[1..]
                .iter()
                .map(|l| {
                    l.binary_search_by_key(&p0.doc, |p| p.doc)
                        .ok()
                        .map(|i| &l[i])
                })
                .collect();
            let Some(others) = others else { continue };
            let count = p0
                .positions
                .iter()
                .filter(|&&start| {
                    others.iter().enumerate().all(|(k, p)| {
                        p.positions
                            .binary_search(&(start + 1 + u32::try_from(k).unwrap_or(0)))
                            .is_ok()
                    })
                })
                .count();
            if count > 0 {
                out.insert(p0.doc, count);
            }
        }
        out
    }

    /// Runs a query; returns the best `k` hits, highest score first.
    #[must_use]
    pub fn search(&self, q: &Query, k: usize) -> Vec<Hit> {
        let excluded: HashSet<DocId> = q
            .excluded
            .iter()
            .filter_map(|t| self.postings.get(t))
            .flatten()
            .map(|p| p.doc)
            .collect();
        let mut scores: HashMap<DocId, f64> = HashMap::new();
        for group in &q.groups {
            // Per clause: doc → contribution. A doc matches the group if it matches every clause.
            let mut clause_scores: Vec<HashMap<DocId, f64>> = Vec::with_capacity(group.len());
            for clause in group {
                let m: HashMap<DocId, f64> = match clause {
                    Clause::Term(t) => self.postings.get(t).map_or_else(HashMap::new, |list| {
                        let idf = self.idf(list.len());
                        list.iter()
                            .map(|p| (p.doc, self.bm25(p.positions.len(), p.doc, idf)))
                            .collect()
                    }),
                    Clause::Phrase(words) => {
                        let docs = self.phrase_docs(words);
                        let idf = self.idf(docs.len());
                        docs.into_iter()
                            .map(|(d, tf)| (d, self.bm25(tf, d, idf)))
                            .collect()
                    }
                };
                clause_scores.push(m);
            }
            // Intersect starting from the smallest map.
            clause_scores.sort_by_key(HashMap::len);
            let Some((first, rest)) = clause_scores.split_first() else {
                continue;
            };
            for (&doc, &s0) in first {
                if excluded.contains(&doc) {
                    continue;
                }
                let others: Option<f64> = rest.iter().map(|m| m.get(&doc).copied()).sum();
                if let Some(s) = others {
                    // OR across groups: keep the best-matching group's score.
                    let total = s0 + s;
                    let e = scores.entry(doc).or_insert(0.0);
                    *e = e.max(total);
                }
            }
        }
        if k == 0 {
            return Vec::new();
        }
        // Size from the match count, not from `k`: `k` is caller-controlled and may be huge
        // (`usize::MAX` = "all hits"); `k + 1` would overflow and a big `k` would over-allocate.
        let mut heap: BinaryHeap<Reverse<Ranked>> =
            BinaryHeap::with_capacity(scores.len().min(k).saturating_add(1));
        for (doc, score) in scores {
            heap.push(Reverse(Ranked(score, doc)));
            if heap.len() > k {
                heap.pop(); // drop the current worst
            }
        }
        let mut hits: Vec<Hit> = heap
            .into_iter()
            .map(|Reverse(Ranked(score, doc))| Hit { doc, score })
            .collect();
        hits.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.doc.cmp(&b.doc)));
        hits
    }

    /// Serializes the index.
    ///
    /// # Errors
    /// Serialization errors (not expected for this data).
    pub fn to_json(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(self)
    }

    /// Loads an index.
    ///
    /// # Errors
    /// Malformed data.
    pub fn from_json(bytes: &[u8]) -> serde_json::Result<Self> {
        serde_json::from_slice(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idx(docs: &[&str]) -> Index {
        let mut i = Index::default();
        for (n, d) in docs.iter().enumerate() {
            i.add(&format!("d{n}"), d);
        }
        i
    }

    fn ids(i: &Index, q: &str) -> Vec<DocId> {
        i.search(&Query::parse(q).unwrap(), 10)
            .into_iter()
            .map(|h| h.doc)
            .collect()
    }

    #[test]
    fn query_parsing() {
        let q = Query::parse(r#"Rust "Borrow  checker" -unsafe OR ownership"#).unwrap();
        assert_eq!(q.groups.len(), 2);
        assert_eq!(
            q.groups[0],
            [
                Clause::Term("rust".into()),
                Clause::Phrase(vec!["borrow".into(), "checker".into()])
            ]
        );
        assert_eq!(q.excluded, ["unsafe"]);
        assert_eq!(Query::parse("\"open"), Err(QueryError::Unterminated));
        assert_eq!(Query::parse("-only"), Err(QueryError::Empty));
        assert_eq!(Query::parse("   "), Err(QueryError::Empty));
    }

    #[test]
    fn boolean_semantics() {
        let i = idx(&[
            "rust ownership borrow",
            "rust unsafe pointers",
            "python ownership",
            "go",
        ]);
        assert_eq!(ids(&i, "rust ownership"), [0], "AND");
        assert_eq!(ids(&i, "rust -unsafe"), [0], "NOT");
        let mut or = ids(&i, "go OR python");
        or.sort_unstable();
        assert_eq!(or, [2, 3]);
        assert!(ids(&i, "missing").is_empty());
        assert!(
            ids(&i, "rust missing").is_empty(),
            "AND with an unknown term matches nothing"
        );
    }

    #[test]
    fn phrases_use_positions() {
        let i = idx(&[
            "the borrow checker rejects it",
            "checker of borrow rules",
            "borrow checker borrow checker",
        ]);
        let hits = i.search(&Query::parse("\"borrow checker\"").unwrap(), 10);
        let docs: Vec<_> = hits.iter().map(|h| h.doc).collect();
        assert_eq!(docs.len(), 2, "doc 1 has both words but not adjacent");
        assert_eq!(docs[0], 2, "two occurrences rank higher");
    }

    #[test]
    fn huge_or_zero_k_is_safe() {
        // Regression: `k = usize::MAX` overflowed `k + 1` (found by the top-k property test).
        let i = idx(&["a b", "a"]);
        let q = Query::parse("a").unwrap();
        assert_eq!(i.search(&q, usize::MAX).len(), 2);
        assert!(i.search(&q, 0).is_empty());
        assert!(Index::default().search(&q, 5).is_empty(), "empty index");
    }

    #[test]
    fn bm25_prefers_rare_terms_and_short_docs() {
        let i = idx(&[
            "common common rare",
            "common common common common common common common rare",
            "common",
            "common",
        ]);
        let h = i.search(&Query::parse("rare").unwrap(), 10);
        assert_eq!(h[0].doc, 0, "shorter document wins at equal tf");
        let rare_idf = i.idf(2);
        let common_idf = i.idf(4);
        assert!(
            rare_idf > common_idf && common_idf > 0.0,
            "idf positive and decreasing in df"
        );
    }
}
