# my-wasm (WebAssembly template)

Pure Rust core + thin `wasm-bindgen` boundary + a static HTML page.

```bash
cp -r templates/wasm-template ../my-wasm && cd ../my-wasm
rustup target add wasm32-unknown-unknown
cargo test                                               # logic, natively
cargo build --release --target wasm32-unknown-unknown    # the .wasm module

# Generate JS bindings (CLI version must equal the wasm-bindgen crate version in Cargo.lock):
cargo install wasm-bindgen-cli --version 0.2.130
wasm-bindgen --target web --out-dir www/pkg target/wasm32-unknown-unknown/release/my_wasm.wasm
python3 -m http.server -d www 8000                       # open http://localhost:8000
```

| Item | Why |
|---|---|
| `core` module with no wasm types | Fast native tests; logic reusable outside the browser |
| `crate-type = ["cdylib", "rlib"]` | `.wasm` output plus native linking for tests |
| `Result<_, JsError>` at the boundary | Rust errors become JS exceptions with a message |
| Input bounds (`width ≤ 1000`) | The page is untrusted input |
| `textContent` in the demo, `s.free()` | No HTML injection; explicit release of Rust objects held by JS |
| Release profile `opt-level = "s"`, LTO, `panic = "abort"` | Smaller download |

Alternatives: `wasm-pack` (bundles the steps above), `trunk` (full Rust web apps), and
frameworks such as Leptos, Yew or Dioxus. See `docs/26-webassembly` in the handbook.
