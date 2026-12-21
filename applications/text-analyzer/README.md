# text-analyzer (beginner)

```bash
cargo run -q -p text-analyzer --bin textstat -- README.md --top 5
cat docs/16-anti-patterns/README.md | cargo run -q -p text-analyzer --bin textstat -- --json
```

Concepts: streaming with `BufRead::lines` (memory ∝ distinct words), `HashMap::entry`,
`&str` slicing with `trim_matches`, chars vs bytes, deterministic sorting of hash map
contents, invalid UTF-8 as an `io::Error`, `anyhow::Context` for messages that name the
file, `serde::Serialize` for `--json`.

Exercises: ignore stop words from a file; count bigrams; process several files in
parallel with Rayon and merge the `HashMap`s.
