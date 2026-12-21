# Anti-Pattern Catalog

## Overview

52 anti-patterns seen in real Rust code and in AI-generated Rust code.
45 entries include code, compiled and run by `mdbook test`. One snippet is
`compile_fail` (entry 9) and is checked to fail compilation. Running
`rustdoc --test` on this page gives 46 tests, all passing. The other 7
entries (17, 36, 42–45, 47) need Tokio, Rayon or Loom, or are about review
practice. They link to the tested code in the repository instead of
repeating it here.

Format: **Symptom → Why it hurts → Fix.** Entries link to the chapter with
the full explanation.

| Area | Entries |
|---|---|
| [Ownership and borrowing](#ownership-and-borrowing) | 1–9 |
| [Error handling](#error-handling) | 10–18 |
| [Types and API design](#types-and-api-design) | 19–29 |
| [Performance](#performance) | 30–38 |
| [Concurrency and async](#concurrency-and-async) | 39–45 |
| [Unsafe and security](#unsafe-and-security) | 46–50 |
| [Project and tooling](#project-and-tooling) | 51–52 |

---

## Ownership and borrowing

### 1. `.clone()` until it compiles

**Why:** each clone of a heap type is an allocation plus a copy, and it hides a design problem: who should own the data? See [ownership](../05-ownership-borrowing/README.md).

```rust
// Bad: clones the whole vector just to read it.
fn total_bad(prices: Vec<u64>) -> u64 { prices.iter().sum() }
let prices = vec![1, 2, 3];
let t = total_bad(prices.clone());
# assert_eq!(t, 6);

// Good: borrow.
fn total(prices: &[u64]) -> u64 { prices.iter().sum() }
assert_eq!(total(&prices), 6);
```

### 2. `&String`, `&Vec<T>`, `&Box<T>` parameters

**Why:** over-restrictive. Callers with a `&str` literal, an array or a slice of a larger vector can't call it.

```rust
fn shout_bad(s: &String) -> String { s.to_uppercase() }
# let _ = shout_bad(&String::from("x"));

fn shout(s: &str) -> String { s.to_uppercase() }
assert_eq!(shout("hi"), "HI");                    // literal
assert_eq!(shout(&String::from("yo")), "YO");     // &String auto-derefs
```

### 3. Taking ownership when a borrow suffices

**Why:** forces callers to clone or give up their value.

```rust
fn count_words_bad(text: String) -> usize { text.split_whitespace().count() }
# let _ = count_words_bad(String::new());
fn count_words(text: &str) -> usize { text.split_whitespace().count() }

let doc = String::from("a b c");
assert_eq!(count_words(&doc), 3);
assert_eq!(doc.len(), 5); // still usable
```

### 4. Borrowing when the function stores the value anyway

**Why:** the reverse mistake. Taking `&str` and calling `.to_string()` inside hides an allocation that callers can't avoid, even when they already have a `String` to give away.

```rust
struct User { name: String }
impl User {
    fn new_bad(name: &str) -> Self { Self { name: name.to_string() } } // always allocates
    fn new(name: impl Into<String>) -> Self { Self { name: name.into() } } // moves a String in for free
}
let owned = String::from("ada");
let u = User::new(owned);           // no copy
let v = User::new("bob");           // allocates once, as it must
# let _ = User::new_bad("x");
assert_eq!((u.name.as_str(), v.name.as_str()), ("ada", "bob"));
```

### 5. Fighting the borrow checker with `Rc<RefCell<T>>` everywhere

**Why:** moves borrow errors from compile time to runtime panics, adds reference counting, and makes ownership unclear. Usually a sign that the data model wants indices or a single owner. See [ownership: alternative designs](../05-ownership-borrowing/README.md).

```rust
use std::{cell::RefCell, rc::Rc};
// Bad: graph nodes owning each other through Rc<RefCell<..>>.
struct NodeBad { edges: Vec<Rc<RefCell<NodeBad>>> }
# let _ = NodeBad { edges: vec![] };

// Good: one owner (the graph), relations as indices.
struct Graph { edges: Vec<Vec<usize>> }
impl Graph {
    fn add_edge(&mut self, a: usize, b: usize) { self.edges[a].push(b); }
}
let mut g = Graph { edges: vec![vec![]; 3] };
g.add_edge(0, 2);
g.add_edge(2, 0); // cycles are trivial and leak-free
assert_eq!(g.edges[2], [0]);
```

### 6. Holding a borrow longer than needed

**Why:** blocks later mutation for no reason. Copy out the small piece you need.

```rust
let mut scores = vec![10, 20, 30];
// Bad (doesn't compile): `best` borrows `scores` while we push.
// let best = scores.iter().max().unwrap(); scores.push(*best + 1);

// Good: copy the value out, then the borrow ends.
let best = *scores.iter().max().expect("non-empty");
scores.push(best + 1);
assert_eq!(scores.last(), Some(&31));
```

### 7. Indexing in a loop instead of iterating

**Why:** a bounds check on every access, off-by-one risk, and less optimizable code.

```rust
let v = vec![1, 2, 3, 4];
let mut sum_bad = 0;
for i in 0..v.len() { sum_bad += v[i]; }
let sum: i32 = v.iter().sum();
let pairs: Vec<i32> = v.windows(2).map(|w| w[1] - w[0]).collect(); // neighbours without indices
assert_eq!((sum_bad, sum, pairs), (10, 10, vec![1, 1, 1]));
```

### 8. `mem::replace` gymnastics instead of `Option::take` / `mem::take`

```rust
#[derive(Default)]
struct Conn { buf: Vec<u8>, peer: Option<String> }
let mut c = Conn { buf: vec![1, 2], peer: Some("x".into()) };
// Bad: clone, then clear.
let _old = c.buf.clone(); c.buf.clear();
// Good: move out and leave an empty value behind; no allocation.
c.buf = vec![1, 2];
let buf = std::mem::take(&mut c.buf);
let peer = c.peer.take();
assert_eq!((buf, peer, c.buf.len()), (vec![1, 2], Some("x".to_string()), 0));
```

### 9. Returning references to locals (and "fixing" it with `'static` or leaks)

**Why:** the reference can't outlive the local. `Box::leak` or `&'static` "fixes" it by leaking memory on every call.

```rust,compile_fail
fn greeting(name: &str) -> &str {
    let s = format!("hello {name}");
    &s // error[E0515]: returns a reference to data owned by the current function
}
```

```rust
// Good: return the owned value.
fn greeting(name: &str) -> String { format!("hello {name}") }
assert_eq!(greeting("ada"), "hello ada");
```

---

## Error handling

### 10. `unwrap()` on input, I/O or parsing

**Why:** a malformed request becomes a crash, which is a denial of service. See [error handling](../06-error-handling/README.md).

```rust
use std::num::ParseIntError;
fn port_bad(s: &str) -> u16 { s.parse().unwrap() } // panics on "abc"
# assert_eq!(port_bad("80"), 80);
fn port(s: &str) -> Result<u16, ParseIntError> { s.trim().parse() }
assert!(port("abc").is_err());
assert_eq!(port(" 8080 "), Ok(8080));
```

### 11. `Result<T, String>` in libraries

**Why:** callers can't match on the failure kind; there is no source chain.

```rust
// Bad
fn load_bad(_: &str) -> Result<u32, String> { Err("not found".into()) }
# let _ = load_bad("x");

// Good: a typed error that callers can match on.
#[derive(Debug, PartialEq)]
enum LoadError { NotFound(String), Invalid { line: usize } }
impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(k) => write!(f, "{k} not found"),
            Self::Invalid { line } => write!(f, "invalid data on line {line}"),
        }
    }
}
impl std::error::Error for LoadError {}
fn load(key: &str) -> Result<u32, LoadError> { Err(LoadError::NotFound(key.into())) }
assert!(matches!(load("x"), Err(LoadError::NotFound(_))));
```

### 12. Silently discarding errors with `let _ =` or `.ok()`

**Why:** failures vanish. If ignoring is intended, say why.

```rust
use std::fmt::Write;
let mut s = String::new();
// Bad: no explanation; a reader can't tell whether this was deliberate.
let _ = write!(s, "a");
// Good: handle the error, or document why it can't happen or doesn't matter.
write!(s, "b").expect("writing to a String never fails");
assert_eq!(s, "ab");
```

### 13. Stringly-typed error matching

```rust
let e = "x".parse::<i32>().unwrap_err();
// Bad: breaks when the message wording changes.
let bad = e.to_string().contains("invalid digit");
// Good: match the kind.
let good = matches!(e.kind(), std::num::IntErrorKind::InvalidDigit);
assert!(bad && good);
```

### 14. Losing the source error

**Why:** the root cause disappears from logs.

```rust
use std::error::Error;
#[derive(Debug)]
struct ConfigError { source: std::num::ParseIntError }
impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("invalid config") }
}
impl Error for ConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> { Some(&self.source) } // keep the chain
}
// Bad: `.map_err(|_| ...)` throws the cause away. Good: wrap it.
fn parse(s: &str) -> Result<u8, ConfigError> { s.parse().map_err(|source| ConfigError { source }) }
let err = parse("300").unwrap_err();
assert!(err.source().is_some());
```

### 15. Panicking in library code for recoverable conditions

```rust
// Bad: the caller can't recover.
fn divide_bad(a: i32, b: i32) -> i32 { assert!(b != 0, "division by zero"); a / b }
# let _ = divide_bad(1, 1);
// Good: report the condition in the type.
fn divide(a: i32, b: i32) -> Option<i32> { a.checked_div(b) } // also catches i32::MIN / -1
assert_eq!(divide(1, 0), None);
assert_eq!(divide(i32::MIN, -1), None);
```

### 16. Leaking internals in public error messages

**Why:** SQL text, file paths and stack traces help attackers. Log the details; return a generic message with a correlation ID. See `crates/error-handling` ([chapter](../06-error-handling/README.md)).

```rust
struct Internal { detail: String }
fn public_message_bad(e: &Internal) -> String { format!("error: {}", e.detail) }
fn public_message(_e: &Internal, request_id: u64) -> String {
    format!("internal error (request {request_id})") // details go to the server log only
}
let e = Internal { detail: "SELECT * FROM users WHERE pw='...' failed".into() };
assert!(public_message_bad(&e).contains("SELECT"));
assert!(!public_message(&e, 42).contains("SELECT"));
```

### 17. `Box<dyn Error>` in a library's public API

**Why:** fine in binaries and tests; in libraries, callers can only downcast or print. Use an enum (entry 11).

### 18. `expect("failed")` messages that say nothing

```rust
let cfg: Option<&str> = Some("x");
// Bad: cfg.expect("failed")
// Good: state the invariant you believed held, so the panic explains the bug.
let v = cfg.expect("config loaded in main() before workers start");
assert_eq!(v, "x");
```

---

## Types and API design

### 19. Primitive obsession

**Why:** `fn transfer(from: u64, to: u64, amount: u64)` lets callers swap arguments silently. See [type-driven design](../03-type-system/README.md).

```rust
#[derive(Debug, Clone, Copy, PartialEq)] struct AccountId(u64);
#[derive(Debug, Clone, Copy, PartialEq)] struct Cents(u64);
fn transfer(from: AccountId, to: AccountId, amount: Cents) -> (AccountId, AccountId, Cents) { (from, to, amount) }
let r = transfer(AccountId(1), AccountId(2), Cents(500));
assert_eq!(r.2, Cents(500));
// transfer(Cents(500), AccountId(1), AccountId(2)) would not compile.
```

### 20. Boolean parameters

```rust
fn render_bad(_text: &str, _bold: bool, _wrap: bool) {}
render_bad("x", true, false); // which is which?

#[derive(Clone, Copy)] enum Weight { Normal, Bold }
#[derive(Clone, Copy)] enum Wrap { No, Words }
fn render(_text: &str, _w: Weight, _wrap: Wrap) {}
render("x", Weight::Bold, Wrap::No);
# let _ = (Weight::Normal, Wrap::Words);
```

### 21. Several `Option` fields that are only valid in combination

**Why:** the type admits invalid states, such as "connected" without a session.

```rust
// Bad: what does session = Some, connected = false mean?
struct ConnBad { connected: bool, session: Option<u64> }
# let _ = ConnBad { connected: false, session: None };

// Good: each state carries exactly its data.
enum Conn { Disconnected, Connected { session: u64 } }
let c = Conn::Connected { session: 7 };
assert!(matches!(c, Conn::Connected { session: 7 }));
# let _ = Conn::Disconnected;
```

### 22. Sentinel values (`-1`, `""`, `0`) instead of `Option`

```rust
fn find_bad(v: &[i32], x: i32) -> i64 { v.iter().position(|&e| e == x).map_or(-1, |i| i as i64) }
fn find(v: &[i32], x: i32) -> Option<usize> { v.iter().position(|&e| e == x) }
assert_eq!(find_bad(&[1], 9), -1);
assert_eq!(find(&[1], 9), None);
```

### 23. Traits with a single implementation, "for mocking"

**Why:** indirection and generics everywhere, for one test. Use a fake, an in-memory adapter or the real thing (AGENTS.md rule 14).

```rust
// Bad: trait Clock { fn now(&self) -> u64; } + struct SystemClock + struct MockClock + generics everywhere.
// Good: pass the value (or a closure) you need.
fn is_expired(expires_at: u64, now: u64) -> bool { now >= expires_at }
assert!(is_expired(10, 10));
assert!(!is_expired(10, 9));
```

### 24. `Deref` to emulate inheritance

**Why:** surprising method resolution, and every method of the target becomes part of your API.

```rust
struct Employee { name: String }
// Bad: impl Deref for Manager { type Target = Employee; ... }
// Good: composition with explicit delegation.
struct Manager { employee: Employee, reports: usize }
impl Manager { fn name(&self) -> &str { &self.employee.name } }
let m = Manager { employee: Employee { name: "ada".into() }, reports: 3 };
assert_eq!((m.name(), m.reports), ("ada", 3));
```

### 25. Everything `pub`

**Why:** every public item is a compatibility promise, and public fields bypass validation.

```rust
mod temp {
    pub struct CelsiusBad { pub value: f64 } // anyone can set -500.0
    pub struct Celsius { value: f64 }        // private field
    impl Celsius {
        pub fn new(value: f64) -> Option<Self> { (value >= -273.15).then_some(Self { value }) }
        pub fn value(&self) -> f64 { self.value }
    }
}
let _bad = temp::CelsiusBad { value: -500.0 };
assert!(temp::Celsius::new(-500.0).is_none());
assert_eq!(temp::Celsius::new(20.0).map(|c| c.value()), Some(20.0));
```

### 26. Missing standard trait implementations on public types

**Why:** users can't print, compare, hash or copy your types without wrappers (Rust API Guidelines C-COMMON-TRAITS).

```rust
// Bad: pub struct Point { x: i32, y: i32 } with no derives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Point { x: i32, y: i32 }
let set: std::collections::HashSet<Point> = [Point::default(), Point { x: 1, y: 2 }].into();
assert_eq!(set.len(), 2);
```

### 27. Implementing `Into` instead of `From`

```rust
struct Meters(f64);
// Bad: impl Into<Meters> for f64 (gives Into only).
// Good: implement From and get Into for free.
impl From<f64> for Meters { fn from(v: f64) -> Self { Meters(v) } }
let m: Meters = 3.5.into();
assert_eq!(m.0, 3.5);
```

### 28. Narrowing with `as`

**Why:** silent truncation and wraparound.

```rust
let big: u64 = 300;
let bad = big as u8;                   // 44: silently wrong
let good = u8::try_from(big);          // Err: overflow is visible
assert_eq!(bad, 44);
assert!(good.is_err());
```

### 29. Exhaustive public enums and structs that will grow

**Why:** adding a variant or field later is a breaking change for downstream code that matches exhaustively or uses struct literals.

```rust
#[non_exhaustive]
#[derive(Debug)]
pub enum Format { Json, Toml }
// Downstream crates must include a `_ =>` arm, so adding `Yaml` later is not breaking.
# let _ = Format::Toml;
let f = Format::Json;
assert!(matches!(f, Format::Json));
```

---

## Performance

All claims here are measured in [benchmarks](../10-performance/benchmarks.md) and [allocations](../04-memory-management/allocations.md), or are noted as general advice.

### 30. Allocating in a hot loop

```rust
let words = ["a", "bb", "ccc"];
// Bad: a new String on every iteration.
let mut n_bad = 0;
for w in words { let upper = w.to_uppercase(); n_bad += upper.len(); }
// Good: reuse one buffer (helps when allocation, not formatting, dominates; measure).
let mut buf = String::new();
let mut n = 0;
for w in words { buf.clear(); buf.extend(w.chars().flat_map(char::to_uppercase)); n += buf.len(); }
assert_eq!(n_bad, n);
```

### 31. `collect()` just to iterate again

```rust
let v = vec![1, 2, 3, 4];
let evens: Vec<_> = v.iter().filter(|x| *x % 2 == 0).collect(); // Bad: intermediate Vec
let sum_bad: i32 = evens.iter().copied().sum();
let sum: i32 = v.iter().filter(|x| *x % 2 == 0).sum();           // Good: stays lazy
assert_eq!(sum_bad, sum);
```

### 32. Not pre-sizing collections whose size you know

```rust
let n = 1000;
let mut bad = Vec::new();                // grows by doubling: about 8 reallocations
for i in 0..n { bad.push(i); }
let mut good = Vec::with_capacity(n);    // one allocation
for i in 0..n { good.push(i); }
let best: Vec<_> = (0..n).collect();     // exact size hint: one allocation
assert_eq!(bad, best);
assert_eq!(good, best);
```

### 33. `format!` for string concatenation in loops

```rust
let parts = ["a", "b", "c"];
let mut bad = String::new();
for p in parts { bad = format!("{bad}{p},"); }   // O(n²): copies everything every time
let good = parts.join(",");                     // one allocation of the exact size
assert_eq!(bad.trim_end_matches(','), good);
```

### 34. `contains` on a `Vec` used as a set

```rust
use std::collections::HashSet;
let banned_vec = vec!["a", "b", "c"];
let banned: HashSet<&str> = banned_vec.iter().copied().collect();
// Bad: O(n) per lookup. Good: O(1) on average.
assert_eq!(banned_vec.contains(&"b"), banned.contains("b"));
```

(For a handful of elements a `Vec` or array scan can be faster. Measure before switching.)

### 35. `Arc<Mutex<T>>` for read-only shared data

```rust
use std::sync::{Arc, Mutex};
let cfg_bad = Arc::new(Mutex::new(vec![1, 2]));    // locks on every read
let cfg = Arc::new(vec![1, 2]);                     // immutable: no lock needed
let c = Arc::clone(&cfg);
let t = std::thread::spawn(move || c.len());
assert_eq!(t.join().expect("thread"), 2);
assert_eq!(cfg_bad.lock().expect("not poisoned").len(), 2);
```

### 36. Parallelizing tiny workloads

**Why:** measured: Rayon was about 270× slower than a sequential loop on 1,000 cheap elements ([results](../10-performance/benchmarks.md#sequential-vs-rayon)). Add a size threshold, or don't parallelize. (Rayon isn't available to `mdbook test`; see `examples/concurrency/src/parallel.rs`.)

### 37. Benchmarking debug builds, or without `black_box`

**Why:** debug builds can be much slower, and without `black_box` the optimizer may delete the work being measured.

```rust
use std::hint::black_box;
// Good pattern (Criterion does this for you): opaque inputs and outputs.
let input = black_box(1000u64);
let out: u64 = (0..input).sum();
black_box(out);
# assert_eq!(out, 499500);
```

### 38. Unbuffered I/O

```rust
use std::io::{BufWriter, Write};
let mut sink = Vec::new();
{
    // Bad: writeln! on an unbuffered File/TcpStream makes one syscall per line.
    // Good: buffer it, and flush explicitly so errors aren't lost when the writer is dropped.
    let mut out = BufWriter::new(&mut sink);
    for i in 0..3 { writeln!(out, "{i}").expect("write to Vec"); }
    out.flush().expect("flush to Vec");
}
assert_eq!(sink, b"0\n1\n2\n");
```

---

## Concurrency and async

### 39. Unbounded channels and queues

**Why:** a fast producer and a slow consumer give unbounded memory growth and no backpressure. See [concurrency](../08-concurrency/README.md).

```rust
use std::sync::mpsc;
let (_tx_bad, _rx_bad) = mpsc::channel::<u32>();      // unbounded
let (tx, rx) = mpsc::sync_channel::<u32>(64);         // bounded: send blocks when full
std::thread::spawn(move || for i in 0..100 { tx.send(i).expect("receiver alive"); });
assert_eq!(rx.iter().count(), 100);
```

### 40. Inconsistent lock ordering (deadlock)

```rust
use std::sync::Mutex;
struct Account { id: u32, balance: Mutex<i64> }
// Bad: lock(from) then lock(to). Two opposite transfers can deadlock.
// Good: always lock in a global order (here, by id).
fn transfer(a: &Account, b: &Account, amount: i64) {
    let (first, second) = if a.id < b.id { (a, b) } else { (b, a) };
    let mut g1 = first.balance.lock().expect("not poisoned");
    let mut g2 = second.balance.lock().expect("not poisoned");
    if std::ptr::eq(first, a) { *g1 -= amount; *g2 += amount } else { *g2 -= amount; *g1 += amount }
}
let (x, y) = (Account { id: 1, balance: Mutex::new(10) }, Account { id: 2, balance: Mutex::new(0) });
transfer(&y, &x, 5);
transfer(&x, &y, 3);
let read = |a: &Account| *a.balance.lock().expect("not poisoned");
assert_eq!((read(&x), read(&y)), (12, -2));
```

The full version is `examples/concurrency/src/locks.rs`.

### 41. Holding a lock while doing slow work

```rust
use std::sync::Mutex;
let cache = Mutex::new(vec![3, 1, 2]);
// Bad: sort (or I/O) while holding the lock: every other thread waits.
// Good: copy out under the lock, work without it.
let mut snapshot = cache.lock().expect("not poisoned").clone();
snapshot.sort();
assert_eq!(snapshot, [1, 2, 3]);
```

### 42. `Relaxed` ordering for publishing data

**Why:** another thread can see the "ready" flag but stale data. Loom detects exactly this bug in `examples/concurrency/tests/loom.rs`. Use `Release` on the store and `Acquire` on the load. See [atomics](../08-concurrency/README.md).

### 43. Blocking inside async tasks

**Why:** `std::thread::sleep`, blocking file or database calls, or long CPU loops stall every task on that worker. Use `tokio::time::sleep` and `spawn_blocking`. See [async patterns](../09-async-programming/patterns.md#blocking-work-inside-async).

### 44. `std::sync::MutexGuard` held across `.await`

**Why:** the future becomes `!Send` (it won't spawn on a multi-threaded runtime), and other tasks can deadlock. Drop the guard before awaiting (`rate_limit.rs`), or use `tokio::sync::Mutex` (`shutdown.rs`).

### 45. Non-cancel-safe futures in `select!` and timeouts

**Why:** silent data loss. Demonstrated by the test `naive_version_loses_a_message_on_timeout` in `examples/async-patterns/src/cancellation.rs`. See [cancellation safety](../09-async-programming/patterns.md#cancellation-safety).

---

## Unsafe and security

### 46. `unsafe` to get around the borrow checker

```rust
// Bad: two `&mut` into one slice via raw pointers, with no proof that they're disjoint.
// Good: the std API does exactly this, soundly.
let mut v = [1, 2, 3, 4];
let (left, right) = v.split_at_mut(2);
left[0] += right[0];
assert_eq!(v, [4, 2, 3, 4]);
```

See [unsafe](../11-unsafe-rust/README.md) for when unsafe *is* justified.

### 47. Unsafe blocks without a `// SAFETY:` justification

**Why:** reviewers can't check an argument that was never written. The workspace enables `clippy::undocumented_unsafe_blocks`. Every unsafe block in `examples/unsafe-rust` shows the expected style.

### 48. Secrets in `Debug` output and logs

```rust
struct ApiKey(String);
impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("ApiKey(<redacted>)") }
}
#[derive(Debug)]
struct Config { endpoint: String, key: ApiKey }
let c = Config { endpoint: "https://example.invalid".into(), key: ApiKey("sk_example_not_real".into()) };
let printed = format!("{c:?}");
assert!(!printed.contains("sk_example"));
# let _ = &c.key.0;
```

Also see `Redacted<T>` in `crates/error-handling` and `#[derive(RedactedDebug)]` in [macros](../12-macros/README.md).

### 49. Unbounded reads of untrusted input

**Why:** a client sending 10 GB exhausts memory. Cap every read (`http.rs` uses `take(MAX + 1)`).

```rust
use std::io::Read;
const MAX: u64 = 1024;
let untrusted = std::io::repeat(b'x').take(10_000); // stands in for a socket
let mut buf = Vec::new();
// Bad: untrusted.read_to_end(&mut buf) with no limit.
untrusted.take(MAX + 1).read_to_end(&mut buf).expect("in-memory read");
let too_large = buf.len() as u64 > MAX;
assert!(too_large);
```

### 50. Building commands, queries or headers by string concatenation

**Why:** injection. Pass arguments separately and use parameterized queries. Validate header values; `http.rs` rejects `\r\n` in paths.

```rust
use std::process::Command;
let user_input = "file.txt; rm -rf /";
// Bad: Command::new("sh").arg("-c").arg(format!("cat {user_input}"))
// Good: no shell; the input is a single argument, never parsed as shell syntax.
let cmd = Command::new("cat").arg(user_input).get_args().count();
assert_eq!(cmd, 1);
```

---

## Project and tooling

### 51. Suppressing warnings without a reason

```rust
// Bad: #[allow(dead_code)] on a whole module, with no comment.
// Good: a narrow `expect` with a reason. It warns once the lint stops firing.
#[expect(dead_code, reason = "used by the upcoming export feature (T-123)")]
fn future_helper() {}
```

### 52. Unnecessary dependencies and default features

**Why:** compile time, attack surface and licence obligations. `rand` for one random number, `lazy_static` where `std::sync::LazyLock` exists, or a whole async runtime for one HTTP call in a CLI. See the [crate selection guide](../../resources/crate-selection-guide.md).

```rust
use std::sync::LazyLock;
// Bad: lazy_static! { static ref TABLE: Vec<u32> = ...; }
static TABLE: LazyLock<Vec<u32>> = LazyLock::new(|| (0..10).map(|i| i * i).collect());
assert_eq!(TABLE[3], 9);
```

---

## Official References

- Rust API Guidelines: <https://rust-lang.github.io/api-guidelines/>
- Clippy lint list: <https://rust-lang.github.io/rust-clippy/master/index.html>
- Rust Design Patterns, "Anti-patterns": <https://rust-unofficial.github.io/patterns/anti_patterns/index.html>
- The Rust Performance Book: <https://nnethercote.github.io/perf-book/>
