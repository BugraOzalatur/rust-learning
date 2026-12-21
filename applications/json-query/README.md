# json-query (beginner)

A small `jq`-like tool: `.field`, `."quoted key"`, `[i]`, `[-1]`, `[]`.

```bash
echo '{"users":[{"name":"ada"},{"name":"linus"}]}' | cargo run -q -p json-query --bin jql -- '.users[].name' -r
```

Concepts: working with untyped JSON (`serde_json::Value`) and when to prefer typed
`#[derive(Deserialize)]` structs instead; a hand-written path parser with byte positions;
**results borrowed from the input** (`Vec<&'v Value>`, a `static NULL` for missing values)
so no JSON is cloned; bounded input size (`Read::take`); serde_json errors with line and
column.

Exercises: add `| length` and `| keys`; add filters `[?(.age > 30)]`; stream large arrays
with `serde_json::Deserializer::from_reader(..).into_iter()`.
