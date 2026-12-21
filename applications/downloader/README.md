# downloader (intermediate): concurrent HTTP downloads

```bash
cargo run -q --release -p downloader --bin fetch -- -o downloads -j 4 \
  https://static.rust-lang.org/rustup/dist/aarch64-apple-darwin/rustup-init
```

| Concern | Implementation |
|---|---|
| Bounded parallelism | `stream::iter(..).buffered(n)`: at most `n` in flight, results in input order |
| Never a half-written final file | Stream to `name.part` → `flush` + `sync_all` → `rename` |
| Resume | Retry sends `Range: bytes=N-`; `206` appends, `200` restarts, `416` discards the partial |
| Retries | Connection errors, stalls, 5xx, 429 with exponential backoff; 4xx fails immediately |
| Stalled connections | Timeout per chunk (`idle_timeout`) instead of a total timeout that would kill large, healthy downloads |
| Size limit | Checked against `Content-Length` up front *and* while streaming (servers can omit or lie) |
| Path traversal | File names from the last URL segment, percent-decoded then reduced to `[A-Za-z0-9._-]`, no leading dot; duplicates get `-1`, `-2` |
| Memory | Constant per download (one chunk + an 8 KiB write buffer) |

Tests use an in-process axum server that injects a disconnect halfway through a body (resume
check: the final file is byte-identical and exactly one Range request was made), stalls, omits
`Content-Length`, and counts concurrent requests (peak must equal the limit).

Not covered: checksums (add `sha2` and verify against a published digest), mirrors,
bandwidth limiting, `ETag`/`If-Range` validation that the remote file didn't change between
attempts (resuming a changed file would splice two versions; `If-Range` prevents it).
