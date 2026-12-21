# Troubleshooting

Symptoms, causes and fixes for the problems Rust developers hit most. The compiler-error examples
on this page are tested: `mdbook test` checks that each failing snippet fails to compile and that
each fix compiles and runs. Whether a snippet fails with *exactly* the error code shown is checked
only by nightly rustdoc (stable rustdoc ignores the code); these were checked with
`RUSTUP_TOOLCHAIN=nightly mdbook test book -c Troubleshooting`, including a negative check with a
deliberately wrong code.

## Borrow checker and ownership errors

### E0382: use of a moved value

```rust,compile_fail,E0382
let names = vec![String::from("a")];
let moved = names;
println!("{}", names.len()); // names was moved on the previous line
# let _ = moved;
```

**Fix:** borrow instead of moving, or clone deliberately when two owners are really needed:

```rust
let names = vec![String::from("a")];
let borrowed = &names;
println!("{} {}", names.len(), borrowed.len());
```

### E0502: mutable borrow while an immutable borrow is alive

```rust,compile_fail,E0502
let mut v = vec![1, 2, 3];
let first = &v[0];
v.push(4); // may reallocate and leave `first` dangling
println!("{first}");
```

**Fix:** finish using the reference before mutating, or copy the value out:

```rust
let mut v = vec![1, 2, 3];
let first = v[0]; // i32 is Copy
v.push(4);
println!("{first}");
```

### E0499: two mutable borrows at once

```rust,compile_fail,E0499
let mut s = String::new();
let a = &mut s;
let b = &mut s;
a.push('x');
b.push('y');
```

**Fix:** sequence the borrows. For disjoint parts of a slice, `split_at_mut` proves to the
compiler that they don't overlap:

```rust
let mut v = [1, 2, 3, 4];
let (left, right) = v.split_at_mut(2);
left[0] += right[0];
assert_eq!(v, [4, 2, 3, 4]);
```

### E0597: borrowed value does not live long enough

```rust,compile_fail,E0597
let r;
{
    let s = String::from("short-lived");
    r = &s;
}
println!("{r}");
```

**Fix:** make the owner live at least as long as the reference, or return an owned value.

### E0106: missing lifetime specifier

```rust,compile_fail,E0106
fn longest(a: &str, b: &str) -> &str {
    if a.len() > b.len() { a } else { b }
}
```

**Fix:** say which inputs the output borrows from:

```rust
fn longest<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.len() > b.len() { a } else { b }
}
assert_eq!(longest("abc", "de"), "abc");
```

### E0373: closure may outlive the borrowed value (threads)

```rust,compile_fail,E0373
let data = vec![1, 2, 3];
let handle = std::thread::spawn(|| println!("{data:?}"));
handle.join().unwrap();
```

**Fix:** `move` the data into the thread, or use scoped threads to borrow it:

```rust
let data = vec![1, 2, 3];
std::thread::scope(|s| {
    s.spawn(|| println!("{data:?}"));
});
println!("still usable: {data:?}");
```

### E0507: cannot move out of a reference

```rust,compile_fail,E0507
struct Job { name: String }
fn take_name(job: &Job) -> String {
    job.name // moving a field out of something we only borrow
}
```

**Fix:** clone, return a reference, or take ownership of the whole value:

```rust
struct Job { name: String }
fn name(job: &Job) -> &str { &job.name }
fn into_name(job: Job) -> String { job.name }
let j = Job { name: "build".into() };
assert_eq!(name(&j), "build");
assert_eq!(into_name(j), "build");
```

### E0716: temporary dropped while borrowed

```rust,compile_fail,E0716
let t: &String;
t = &String::from("dropped at the end of this statement");
println!("{t}");
```

(`let t = &String::from(…);` would compile: in a `let` initializer the temporary's lifetime is
extended to the variable's scope. A later assignment gets no such extension.)

**Fix:** bind the temporary to a variable so it lives long enough.

## Type and trait errors

### E0308: mismatched types

```rust,compile_fail,E0308
let port: u16 = 70_000u32;
```

**Fix:** convert explicitly. `try_from` for narrowing, never `as`:

```rust
let port = u16::try_from(8080u32).expect("fits");
assert!(u16::try_from(70_000u32).is_err());
# let _ = port;
```

### E0277: trait bound not satisfied

```rust,compile_fail,E0277
use std::collections::HashSet;
#[derive(PartialEq)]
struct Point { x: f64, y: f64 }
let set: HashSet<Point> = vec![Point { x: 0.0, y: 0.0 }].into_iter().collect(); // Point is not Eq + Hash
```

(Calling `insert` on such a map reports E0599 instead: the method exists, but its trait bounds
aren't satisfied. Same cause, same fix.)

**Fix:** derive the traits when they're meaningful. `f64` isn't `Eq` or `Hash` because of NaN, so
key by an integer representation or use a different key type:

```rust
use std::collections::HashMap;
#[derive(PartialEq, Eq, Hash)]
struct Cell { x: i64, y: i64 }
let mut m = HashMap::new();
m.insert(Cell { x: 0, y: 0 }, "origin");
assert_eq!(m.len(), 1);
```

A common async variant: "future cannot be sent between threads safely", when a `!Send` value like
`Rc` or a `std::sync::MutexGuard` is held across `.await` in a spawned task. Drop it before the
await, or use `Arc` or `tokio::sync::Mutex`.

## Cargo and build problems

| Symptom | Cause | Fix |
|---|---|---|
| `package X links to the native library Y, but it conflicts with a previous package` | Two crates declare the same `links` value, even through an optional dependency | Use one version of the native binding; or separate workspaces (this repo, DECISIONS.md D-026) |
| `package X requires rustc 1.NN` | Dependency MSRV above your toolchain | `rustup update`, or pin an older version with `cargo update -p X --precise V`; check with `cargo +MSRV check` |
| A feature appears enabled that you didn't enable | Cargo **unifies features** across the dependency graph | `cargo tree -e features -i X` shows who enables it |
| `linker cc not found` / `link.exe not found` | No C toolchain | Install build tools (Xcode CLT, build-essential, MSVC) |
| OpenSSL headers not found | `native-tls`/`openssl-sys` in the tree | Prefer rustls features (`default-features = false, features = ["rustls"]`) |
| Very slow builds | Large dependency trees, full debug info, fat LTO in dev | `cargo build --timings`; reduce features; `debug = "line-tables-only"`; keep LTO for release |
| `cargo` not found right after installing with Homebrew's `rustup` | Keg-only install | Add `/opt/homebrew/opt/rustup/bin` to `PATH` (CLAUDE.md in this repo) |
| Different versions of one crate in the tree | Incompatible version requirements | `cargo tree -d`; `cargo deny check bans` warns |

## Runtime problems

| Symptom | Likely cause | Fix |
|---|---|---|
| `thread 'main' panicked at … called Option::unwrap() on a None value` | `unwrap` on missing data | Handle the `None`; `RUST_BACKTRACE=1` shows where |
| `Cannot start a runtime from within a runtime` | `block_on` or `#[tokio::main]` inside async code | Use `.await`; for sync code called from async, use `spawn_blocking` |
| Async service stalls under load, CPU low | Blocking call on a runtime worker (`std::thread::sleep`, sync I/O, heavy CPU) | `spawn_blocking` or a dedicated pool; `tokio-console` helps find them |
| Memory grows without bound | Unbounded channel, cache or buffer; `Rc` cycle | Bound everything; `Weak` for back-references; heap profiling |
| Deadlock | Lock order inversion; a `std::sync::Mutex` guard held across `.await` | Consistent lock order; drop guards before awaiting |
| `thread … has overflowed its stack` | Deep recursion, large arrays on the stack | Iterate instead of recursing; `Box` large values; bigger stacks with `thread::Builder::stack_size` |
| Release build behaves differently from debug | Integer overflow wraps in release; UB in `unsafe` code; timing | `overflow-checks = true` to test; Miri for unsafe code |
| `PoisonError` | A thread panicked while holding the lock | Fix the panic; `into_inner()` if the data stays consistent |
| Test passes alone, fails in the suite | Shared global state, ports, files, env vars | Per-test resources ([Testing](../17-testing/README.md#flaky-tests)) |

## Application-specific troubleshooting

Each production application has its own symptom → cause → fix table:
[rest-api](../../applications/rest-api/TROUBLESHOOTING.md) ·
[job-queue](../../applications/job-queue/TROUBLESHOOTING.md) ·
[dataproc](../../applications/dataproc/TROUBLESHOOTING.md).

## Getting more information

- `rustc --explain E0502` prints the long explanation of any error code.
- `RUST_BACKTRACE=1` (or `full`) for panic backtraces; `RUST_LOG=debug` for `tracing` output.
- `cargo tree`, `cargo tree -d`, `cargo tree -e features` for dependency questions.
- [Debugging](../18-debugging/README.md) for debuggers, profilers and sanitizers.
