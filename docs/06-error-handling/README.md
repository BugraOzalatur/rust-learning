# Professional Error Handling

## Overview

Rust separates **recoverable** errors (`Result<T, E>`) from **bugs**
(`panic!`). Errors are ordinary values, visible in function signatures and
propagated with `?`. This chapter explains the mechanics, then gives
strategies for libraries, CLIs, web APIs, workers and embedded code.

Executable companion: [`crates/error-handling`](../../crates/error-handling/src/lib.rs),
a reusable crate providing an error classification (`ErrorKind`), an
application-boundary error (`AppError`) that separates public messages
from internal causes, chain rendering and secret redaction. It is used by
[`applications/todo-cli`](../../applications/todo-cli/src/lib.rs).

## Option and Result

```rust
fn parse_kv(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.split_once('=')?;      // `?` on Option: return None early
    Some((k.trim(), v.trim()))
}

fn parse_port(s: &str) -> Result<u16, std::num::ParseIntError> {
    let port = s.trim().parse::<u16>()?;     // `?` on Result: return Err early, converting via From
    Ok(port)
}

assert_eq!(parse_kv("a = 1"), Some(("a", "1")));
assert!(parse_port("http").is_err());
```

Useful combinators: `ok_or` / `ok_or_else` (Option → Result), `.ok()`
(Result → Option), `map_err`, `and_then`, `unwrap_or_default`,
`transpose`, and `collect::<Result<Vec<_>, _>>()`, which stops at the first
error.

## How `?` works

`expr?` on a `Result<T, E>` in a function returning `Result<_, F>` desugars
(roughly) to:

```rust,ignore
match expr {
    Ok(v) => v,
    Err(e) => return Err(From::from(e)),   // the conversion point
}
```

So implementing `From<LowLevelError> for MyError` makes `?` convert
automatically. `thiserror`'s `#[from]` attribute generates exactly that
impl.

## Panic: for bugs, not for expected failures

| Use `panic!`/`unwrap`/`expect` when | Return `Result` when |
|---|---|
| An invariant is broken (a bug) | Input is invalid |
| In tests, examples, prototypes | Files or network can fail |
| A failure is truly impossible and you can explain why in `expect("...")` | Anything a caller might want to handle |

Prefer `expect("why this cannot fail")` over `unwrap()` in non-test code.
The message is documentation and shows up in the panic report.
This repository enables `clippy::unwrap_used` outside tests.

## Designing error types

### Libraries: precise, typed enums

```rust,ignore
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("missing key `{0}`")]
    Missing(String),
    #[error("invalid value for `{key}`")]
    Invalid { key: String, #[source] source: std::num::ParseIntError },
    #[error("cannot read config file")]
    Io(#[from] std::io::Error),
}
```

Guidelines (aligned with the Rust API Guidelines, C-GOOD-ERR):

- Implement `std::error::Error + Send + Sync + 'static`, plus `Debug` and
  `Display`.
- `Display` is lowercase, has no trailing punctuation and describes **this
  layer only**. Do not repeat the source's message; expose it through
  `source()`, so error reporters can print the chain without duplicates.
- Mark enums `#[non_exhaustive]` if you may add variants later.
- Don't expose dependency error types in your public API unless you want
  that dependency to become part of your semver contract.

### Applications: context and classification

Applications care about **what to do** (retry? return 404? exit 65?) and
**what to log**. Two common approaches:

- **`anyhow::Error`** with `.context("loading config")`: quick, good for
  CLIs and `main`, but callers can't easily match on the cause (only by
  downcasting).
- **A classification enum** at the boundary, as in this repository's
  `AppError`/`ErrorKind`:

```rust,ignore
{{#include ../../crates/error-handling/tests/boundary.rs}}
```

### `thiserror` vs `anyhow`

| | `thiserror` | `anyhow` |
|---|---|---|
| Purpose | Derive `Error` for **your own** types | One **opaque** error type for apps |
| Callers can `match` | Yes | Only by downcasting |
| Context | Via fields/variants | `.context()` / `.with_context()` |
| Best for | Libraries, domain errors | Binaries, scripts, top-level `main` |
| Versions checked on 2026-12-12 | 2.0.21 (MSRV 1.77) | 1.0.105 (MSRV 1.68) |

They combine well: libraries use `thiserror`, and the binary wraps
everything in `anyhow` or in a boundary type.

## Strategies by application type

| Context | Strategy |
|---|---|
| **Library** | `thiserror` enum per module or crate; no panics on bad input; no logging (let the app decide); `#[non_exhaustive]` |
| **CLI** | `anyhow` or a boundary type in `main`; print the full chain to stderr (the user is the operator); map kinds to exit codes (`sysexits` convention, see `ErrorKind::exit_code`) |
| **Web API** | Map to HTTP status **once**, at the edge; the client gets a generic message plus a request ID, and logs get the full chain; never echo SQL, paths or stack traces to clients |
| **Microservice / worker** | Classify as retryable or permanent; retry only idempotent operations, with backoff, jitter and a budget; dead-letter permanent failures |
| **Embedded (`no_std`)** | Small `Copy` error enums; no allocation; `core::error::Error` is available in `core` (stable since 1.81); `panic-halt`/`panic-probe` handlers |

## Retryable, timeout and validation errors

`ErrorKind::is_retryable()` marks `Timeout`, `Unavailable` and
`RateLimited`. That is only a **hint**: a retry is safe only if the
operation is idempotent. Validation errors are never retryable. Timeouts
are ambiguous for writes, because the operation may have succeeded; use
idempotency keys.

## Not leaking sensitive information

- The `Display` text of an `AppError` is only the public message. The
  internal cause is reachable only via `source()`, which goes to logs. For
  `ErrorKind::Internal`, `public_message()` ignores the stored text
  entirely (tested: `internal_errors_never_expose_details`).
- Wrap secrets in `Redacted<T>` so that `{:?}` on a config struct can't print them.
- Be careful with `#[derive(Debug)]` on types holding passwords or tokens,
  and with logging the `Debug` output of requests.

## Common Mistakes / Anti-Patterns

| Anti-pattern | Consequence | Fix |
|---|---|---|
| `let _ = fallible();` | Silent failure | Handle it, propagate it, or log it with a reason |
| `.unwrap()` on input or I/O | Crash = denial of service | `?` plus a typed error |
| `Result<T, String>` | No matching, no source chain | An enum with `thiserror` |
| `Display` that includes the source message *and* exposes `source()` | Duplicated text in reports | Pick one; prefer `source()` |
| Mapping every error to 500 | Clients can't react | Classify (`ErrorKind`) |
| Logging an error at every layer | Noisy, duplicated logs | Log once, at the boundary that handles it |
| Retrying everything forever | Retry storms, duplicates | Retry budget, backoff, idempotency |

## Testing errors

Assert on **variants and kinds**, not on message strings, except at the
boundary where the message *is* the contract. See the tests in
[`crates/error-handling`](../../crates/error-handling/src/lib.rs) and
[`applications/todo-cli/tests/cli.rs`](../../applications/todo-cli/tests/cli.rs)
(which checks exit codes end to end).

## Official References

- Rust Book, ch. 9 "Error Handling": <https://doc.rust-lang.org/book/ch09-00-error-handling.html>
- `std::error::Error`: <https://doc.rust-lang.org/std/error/trait.Error.html>
- Rust API Guidelines, C-GOOD-ERR: <https://rust-lang.github.io/api-guidelines/interoperability.html#error-types-are-meaningful-and-well-behaved-c-good-err>
- thiserror: <https://docs.rs/thiserror> · anyhow: <https://docs.rs/anyhow>
- `sysexits.h` conventions: FreeBSD manual page `sysexits(3)`
