# search-engine (advanced): full-text search with BM25

```bash
cargo run -q --release -p search-engine -- index docs --out /tmp/idx.json
cargo run -q --release -p search-engine -- query 'tokio "cancellation safety" -unsafe' --index /tmp/idx.json -k 5
```

Query syntax: terms are ANDed; `a OR b` separates alternatives; `-term` excludes; `"exact phrase"`.

## Algorithms

| Part | Implementation | Complexity |
|---|---|---|
| Tokenizer | Split on non-alphanumeric (Unicode), lowercase. No stemming or stop words | O(text) |
| Inverted index | `HashMap<term, Vec<Posting{doc, positions}>>`; postings sorted by doc id because ids only grow | add: O(tokens · log distinct-terms-in-doc) |
| AND | Score map per clause, intersected starting from the smallest | O(Σ postings of the clauses) |
| Phrase | Walk the first term's postings, binary-search the others' doc and positions | O(p₀ · (t · log p + positions · t · log positions)) |
| Ranking | Okapi BM25, k1 = 1.2, b = 0.75, `idf = ln(1 + (N − df + 0.5)/(df + 0.5))` (always > 0) | O(1) per (term, doc) |
| Top-k | Min-heap capped at k | O(m log k) for m matches |
| Persistence | Whole index as JSON (serde) | O(index size) |

Ties are broken by lower doc id, so results are deterministic (the property test depends on it).

## Resource use

Memory ≈ total token positions × 4 bytes + one posting per (term, doc) + the term dictionary.
For this repository's `docs/` (28 files, 243 979 bytes of Markdown, 4 044 distinct terms) the JSON
index file is 551 204 bytes, about 2.3× the input, because JSON writes every position as decimal text.
Real engines compress postings with delta + variable-byte or bit-packed encoding (Lucene, `tantivy`).

## Measurements

Apple M5, rustc 1.100.1, `--release`, single run on `docs/`:

| Step | Time |
|---|---|
| Index 28 files | 17.8 ms (includes reading the files) |
| Load index (JSON parse) | 1.7–3.6 ms |
| Query (`"borrow checker"`, `tokio -unsafe`, `arc OR rc mutex`, `cancellation safety`) | 2.4–4.7 µs |

At this size, loading the index dominates. Queries are microseconds because postings lists are short.

## Failure modes and limits

- `"unterminated` → `QueryError::Unterminated`; a query with only exclusions → `QueryError::Empty` (CLI exits non-zero).
- `k` is caller-controlled: `usize::MAX` once overflowed `k + 1`. The property test found it; it's fixed and has a regression test.
- Non-UTF-8 or unreadable files are skipped with a message; symlinks are not followed; directory depth is capped at 32.
- No incremental deletes or updates (they would need tombstones plus segment merging); the whole index lives in memory; no stemming, so `borrow` ≠ `borrowing`; no fuzzy matching.
- `DocId` is `u32`: more than 2³² documents panics with a message.

## Testing

Unit tests for query parsing, boolean semantics, phrase adjacency (words present but not adjacent
don't match), BM25 properties (shorter doc ranks higher at equal tf; idf positive and decreasing in df),
and the k = 0 / k = MAX / empty-index edge cases. Property tests: heap top-k equals the prefix of the
full ranking, and a JSON round trip gives identical results. A CLI end-to-end test (index a temp
directory, run a phrase query, reject a malformed query).

For production use: `tantivy` (Lucene-like, segments, compression), or an external engine.
