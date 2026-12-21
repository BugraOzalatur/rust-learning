# Security Engineering in Rust

## Overview

Safe Rust gives memory safety and freedom from data races. That removes the bug classes behind a
large share of historical vulnerabilities in C and C++. Logic flaws, injection, broken
authorization, resource exhaustion, secret leakage, supply-chain compromise and misuse of
cryptography are all still possible. This chapter separates what the language **guarantees** from
what **you** have to engineer, and shows each control in code that runs in this repository.

## What Rust guarantees and what it doesn't

| Property | Status in safe Rust | Notes |
|---|---|---|
| No use after free, double free, dangling references | *Guarantee* | Borrow checker and ownership |
| No out-of-bounds memory access | *Guarantee* | Indexing is checked; it **panics** instead |
| No data races | *Guarantee* | `Send`/`Sync`; race *conditions* (logic) remain possible |
| No uninitialized reads | *Guarantee* | |
| No integer overflow | **No** | Panics in debug builds, **wraps** in release builds by default (`overflow-checks = false`); use `checked_*`/`try_from` |
| No panics | **No** | A panic reachable from input is a denial of service |
| No memory leaks | **No** | `Rc` cycles, `mem::forget`, `Box::leak` are safe |
| No deadlocks | **No** | |
| No resource exhaustion | **No** | Unbounded `Vec`, queues, `read_to_end` on untrusted streams |
| No logic or authorization bugs | **No** | |
| Safety of `unsafe` code and FFI | **No**: your proof obligation | Bugs there break every guarantee above ([chapter 11](../11-unsafe-rust/README.md)) |
| Safety of dependencies | **No** | They can contain `unsafe`, build scripts and proc macros that run at compile time |

## Threat modelling

A threat model answers four questions: *what are we protecting, from whom, how could it fail, and
what stops that?* A table per component is enough. Here's a summary of the models written for the
three production applications in this repository (each has a full SECURITY.md):

| Application | Assets | Adversaries | Top threats | Key controls |
|---|---|---|---|---|
| `rest-api` | Accounts, tasks, DB credentials | Anonymous clients; authenticated users | Credential stuffing, user enumeration, IDOR, SQL injection, resource exhaustion, secret leakage | Argon2id, per-IP rate limits, dummy-hash timing, owner in every `WHERE`, bound parameters, body/time/pool limits, generic 500s |
| `job-queue` | Job payloads, at-least-once guarantee | API clients; a crashed or partitioned worker | Duplicate execution, lost jobs, a stale worker overwriting results, payload abuse, queue flooding | Lease fencing tokens, reaper, idempotency keys, payload size limit, bounded claims |
| `dataproc` | Correctness of outputs; host memory | Producers of malformed or hostile input files | Memory exhaustion, silent corruption, partial outputs | Record-size and group limits, strict typing with rejects, atomic publication |

Methods like STRIDE (spoofing, tampering, repudiation, information disclosure, denial of service,
elevation of privilege) are useful as a checklist when filling in the "top threats" column.

## Untrusted input

**Rule:** every byte from outside the process is hostile until validated: network, files,
environment, CLI arguments, database rows written by other systems.

### Parse, don't validate

Turn input into types that can only hold valid values, at the boundary. Then the rest of the code
can't forget a check. Examples: the validated `Sku` newtype in the hexagonal example; dataproc's
schema-typed `Value`; `Cron::parse` producing bitsets. `#[serde(deny_unknown_fields)]` blocks mass
assignment: rest-api rejects an `owner_id` field in a request body with 400.

### Bound everything

| Resource | Bound | Example |
|---|---|---|
| Request body | `DefaultBodyLimit` / `RequestBodyLimitLayer` | rest-api: 64 KiB → 413 (a regression test exists: it used to be 400) |
| Line or record length | `Read::take(limit)` before `read_until` | dataproc `max_record_bytes` (regression test) |
| Collection size | Count and reject | dataproc `max_groups`; ttl-cache capacity |
| Queue length | Bounded channels | every async app (AGENTS.md rule 18) |
| Concurrency | `Semaphore` | rest-api: password hashing permits; reverse-proxy: concurrency limit |
| Time | Timeouts on every network call | reqwest/axum timeouts, `tokio::time::timeout` |
| Pagination | Validated `limit`/`offset` | rest-api → 422 |

### Panics are denial of service

`unwrap()` on input, slicing with untrusted indices, `as` casts that truncate and arithmetic that
overflows can all bring down a request or a process. The workspace lints warn on `unwrap_used`
outside tests. Use `get()`, `checked_*`, `try_from` and `?` on every input path. In servers, a
panic in a request handler is caught per task by Tokio, but a panic while holding a `std::sync::Mutex`
poisons it.

### Injection

- **SQL:** always bind parameters (sqlx `bind`, rusqlite `params!`). For `LIKE` searches, escape
  `%`, `_` and the escape character too (rest-api does, and a test sends `' OR 1=1 --`).
- **Shell:** `std::process::Command` with separate `.arg()`s never involves a shell. Don't build a
  `sh -c` string from input.
- **Paths:** reject `..` components and absolute paths from input, or canonicalize and check the
  prefix. Beware time-of-check to time-of-use races.
- **Output formats:** serialize with libraries (`serde_json`, the `csv` writer), never with
  `format!`. Spreadsheet formula injection (`=cmd()`) survives correct CSV quoting (dataproc SECURITY.md).
- **Logs:** log structured fields, not formatted strings from input, so newlines can't forge entries.

### Server-side request forgery

A service that fetches URLs supplied by users (webhooks, previews) can be aimed at internal
addresses such as `169.254.169.254` or `localhost:5432`. Mitigations: an allow-list of hosts;
resolve the name, reject loopback, private and link-local addresses, and connect to the resolved
address you checked (otherwise DNS rebinding bypasses the check); egress firewall rules. The
`notifier` application in this repository delivers to configured subscriber URLs **without** these
checks. It's a known gap, acceptable only because subscribers are trusted configuration there.

## Authentication and passwords

Store passwords with a memory-hard password hash (Argon2id), never a fast hash. The work is
CPU-heavy, so it runs on the blocking pool, bounded by a semaphore so that a login flood can't
exhaust the pool (from `applications/rest-api/src/auth.rs`):

```rust,ignore
{{#include ../../applications/rest-api/src/auth.rs:argon2}}
```

Avoid user enumeration through timing: when the user doesn't exist, verify against a dummy hash
so both paths cost one Argon2 run:

```rust,ignore
{{#include ../../applications/rest-api/src/auth.rs:dummy_verify}}
```

Session tokens: 256 bits from the OS RNG; store only their SHA-256 in the database, so a database
leak doesn't leak usable tokens. A fast hash is fine here: the input has 256 bits of entropy,
unlike a password. Compare secrets in constant time (next section), and enforce expiry in the
query, not only in application code.

## Cryptography: use, don't build

**Rule (AGENTS.md):** never implement cryptographic algorithms yourself. Use reviewed libraries:

| Need | Crates (verified in this repo) | Notes |
|---|---|---|
| Password hashing | `argon2` (RustCrypto) | Argon2id defaults: m = 19 MiB, t = 2, p = 1 |
| HMAC, SHA-2, RNG, AEAD | `aws-lc-rs` (here); `ring` and RustCrypto crates are alternatives | `aws-lc-rs` is the default crypto provider of rustls 0.23 |
| TLS | `rustls` | No OpenSSL dependency; used by sqlx/reqwest here |
| Secrets in memory | `secrecy`, `zeroize` | Zero on drop; `Redacted<T>` below doesn't |

Message authentication with a constant-time comparison, from the notifier's webhook signatures:

```rust,ignore
{{#include ../../applications/notifier/src/lib.rs:verify_signature}}
```

`hmac::verify` compares in constant time. Comparing tags with `==` on slices leaks, through timing,
how many leading bytes matched. The signed message includes a timestamp, and receivers must reject
old timestamps to stop replay attacks.

## Secrets

1. **Never in source, tests, examples, images or logs.** `compose.yaml` files here hold a local
   placeholder (`local-dev-only`); real values come from the environment or a secret store.
2. **Keep them out of `Debug`.** A `#[derive(Debug)]` config struct printed in a log line is the
   most common leak. Wrap secrets so formatting can't reveal them (`crates/error-handling`):

```rust,ignore
{{#include ../../crates/error-handling/src/redacted.rs:redacted}}
```

3. **Errors must not leak internals.** Database errors, file paths and stack traces belong in logs,
   not in responses. The error type enforces that internal errors always show a generic message,
   whatever text they were built with:

```rust,ignore
{{#include ../../crates/error-handling/src/lib.rs:public_message}}
```

4. **Check what actually ships.** The production apps were verified by grepping container logs for
   tokens and passwords (0 lines) and inspecting `docker history` for secrets in layers.

## Unsafe code and FFI

`unsafe` doesn't turn off the borrow checker; it allows five extra operations whose preconditions
you must prove. This repository's policy: `unsafe_code = "deny"` workspace-wide; crates that need
it opt out explicitly; every block has a `// SAFETY:` comment (enforced by
`clippy::undocumented_unsafe_blocks`); every `unsafe fn` documents `# Safety`; tests run under Miri.
Keep unsafe code small and behind a safe API that can't be misused. A sound abstraction makes UB
impossible from safe callers ([chapter 11](../11-unsafe-rust/README.md)). At FFI boundaries,
validate everything coming from C (null, lengths, UTF-8, lifetimes) and never let a panic unwind
across `extern "C"`.

## Supply chain

Every dependency is code you run, at build time too (`build.rs`, proc macros).

| Control | Tool | This repo |
|---|---|---|
| Known vulnerabilities, yanked crates | `cargo deny check advisories` / `cargo audit` (RustSec) | CI job; `cargo deny check` in the quality gate |
| License policy | `cargo deny check licenses` | allow-list in `deny.toml`; crate-scoped exceptions only |
| Banned or duplicate crates, wildcard versions | `cargo deny check bans` | `wildcards = "deny"` |
| Unknown registries or git sources | `cargo deny check sources` | crates.io only |
| Reproducible resolution | Committed `Cargo.lock`, `--locked` in CI | yes |
| Choosing dependencies | Maintenance, `unsafe` use, transitive count, owners | `resources/crate-selection-guide.md` |
| Reviewing third-party code | `cargo vet`, `cargo crev` | not used here |

Fewer dependencies mean a smaller attack surface (AGENTS.md rule 15). For example, dataproc needs
only `csv`, `serde_json` and the standard library for its whole engine.

## Denial of service by algorithmic complexity

- `std::collections::HashMap` uses SipHash with random keys by default (*guarantee* of the std
  docs: resistance to HashDoS). Switching to a faster non-keyed hasher (FxHash, `ahash` without
  random state) on attacker-controlled keys brings back collision attacks.
- Regular expressions: the `regex` crate guarantees linear-time matching (no backtracking), so
  catastrophic backtracking isn't possible. Still bound the input size.
- Deserialization: bound input size before parsing. `serde_json` limits recursion depth to 128 by
  default (*implementation detail*).

## Deployment hardening

- Containers: multi-stage builds, distroless or scratch runtime images, a non-root user, no shell.
  Applied and verified for rest-api and job-queue ([chapter 31](../31-devops/README.md)).
- Terminate TLS at a proxy or with rustls. Trust `X-Forwarded-For` only from a known proxy, or
  clients will spoof their IP to evade rate limits (rest-api `TRUST_FORWARDED_FOR`).
- Least privilege for database users; separate migration credentials from runtime credentials.
- `overflow-checks = true` in the release profile is a reasonable choice for security-sensitive
  services: wrapping silently is worse than a panic. Measure the cost first.

## Security review checklist

- [ ] Threat model written: assets, adversaries, threats, controls, accepted risks
- [ ] Every input parsed into validated types at the boundary; unknown fields rejected
- [ ] Every size, count, queue, connection and duration bounded
- [ ] No `unwrap`, unchecked indexing, truncating `as` or unchecked arithmetic on input paths
- [ ] SQL parameters bound; no shell strings; paths constrained; outputs serialized by libraries
- [ ] Passwords: Argon2id on a bounded blocking pool; no enumeration by response or timing
- [ ] Secrets: none in source or images; `Redacted`/`secrecy` in structs; no secrets in logs or errors
- [ ] Cryptography from reviewed crates only; constant-time comparison of secrets
- [ ] `unsafe` justified, documented, minimal, and Miri-tested
- [ ] `cargo deny check` green; `Cargo.lock` committed; new dependencies reviewed
- [ ] Container non-root, minimal, without secrets; TLS and proxy trust configured

## Related

- [Error handling](../06-error-handling/README.md): public vs internal errors
- [Unsafe Rust](../11-unsafe-rust/README.md)
- [Testing](../17-testing/README.md): fuzzing and failure-path tests
- [Anti-patterns](../16-anti-patterns/README.md)
