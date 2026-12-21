# Rust Cheat Sheet

## Ownership and borrowing
```text
let b = a;          move (a unusable) unless a: Copy
let b = a.clone();  explicit deep copy
&x / &mut x         shared (many) XOR mutable (one) borrow
std::mem::take(&mut x)      move out, leave Default
std::mem::replace(&mut x,v) move out, put v
Option::take(&mut opt)      move out, leave None
```

## Parameter types
```text
read text           &str          (not &String)
read sequence       &[T]          (not &Vec<T>)
modify in place     &mut T / &mut [T]
store/consume       T             (caller decides whether to clone)
flexible ctor       impl Into<String>, impl AsRef<Path>
```

## Errors
```text
?                         propagate (converts via From)
.ok_or(e)? / .ok_or_else(|| e)?   Option -> Result
.map_err(MyErr::Io)?      convert explicitly
.expect("why it can't fail")      bugs only
collect::<Result<Vec<_>,_>>()      stop at first error
```

## Smart pointers
```text
Box<T>       one owner, heap        Rc<T>/Arc<T>   shared (1 thread / many)
Weak<T>      non-owning back-link   Cell/RefCell   interior mutability, 1 thread
Mutex/RwLock interior mutability, threads   Cow<'a, T>   borrow or own
```

## Cargo
```bash
cargo new app / cargo new --lib lib     # create
cargo check                             # fast type check
cargo clippy --all-targets -- -D warnings
cargo fmt --all
cargo test [-p crate] [name_filter] [-- --nocapture]
cargo test --doc
cargo doc --open --no-deps
cargo run --release --example tour
cargo tree -d                           # duplicate dependencies
cargo build --timings                   # compile-time profile
cargo rustc --release -- --emit=asm     # look at assembly
```

## Integer semantics
```text
a + b            debug: panic on overflow; release: wrap (unless overflow-checks = true)
checked_add      Option            saturating_add   clamp
wrapping_add     modular           overflowing_add  (value, bool)
u8::try_from(x)  checked narrowing x as u8          truncating (avoid)
```

## Concurrency
```text
thread::scope(|s| s.spawn(..))   borrow from the stack, joined automatically
thread::spawn(move || ..)        'static + Send
mpsc::sync_channel(n)            bounded channel (backpressure)
Arc<Mutex<T>>                    shared mutable state
AtomicU64::fetch_add(1, Relaxed) counters (Relaxed is fine for pure counters)
```
