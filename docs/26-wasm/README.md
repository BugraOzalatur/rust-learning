# WebAssembly

## Targets

| Target | Runs in | Use |
|---|---|---|
| `wasm32-unknown-unknown` | Browsers, Node (with JS glue) | Web modules; no OS interface |
| `wasm32-wasip1` / `wasm32-wasip2` | WASI runtimes (Wasmtime, Wasmer), edge platforms | Server-side and plugin sandboxes with capability-based OS access |

## Ecosystem

Versions from `cargo info` on 2026-12-13; *used here* means compiled and tested in this repository, otherwise listed for orientation only.

| Crate / tool | Version | Role | Status |
|---|---|---|---|
| `wasm-bindgen` + `wasm-bindgen-cli` | 0.2.130 | Rust ↔ JS bindings and glue generation | *used here* (template; called from Node) |
| `js-sys`, `web-sys` | — | Bindings to JS built-ins and Web APIs | orientation |
| `wasm-pack` | tool | Build and package for npm | orientation |
| `leptos`, `dioxus`, `yew` | see [Web](../22-web/README.md) | Full UI frameworks | orientation |

## The template

[`templates/wasm-template`](../../templates/wasm-template): a library compiled to
`wasm32-unknown-unknown` with `wasm-bindgen` exports. Verified: the release `.wasm` is 53 KB and was
called from Node through `wasm-bindgen-cli` glue. The logic is plain Rust tested natively with
`cargo test`; only the thin export layer is WASM-specific.

## Engineering rules

1. **Keep the boundary coarse.** Each JS ↔ WASM call has overhead, and strings are copied and
   re-encoded (UTF-16 ↔ UTF-8). Pass batches, not per-item calls.
2. **Size matters** for downloads: `opt-level = "s"`/`"z"`, LTO, `panic = "abort"`, `wasm-opt`;
   avoid formatting machinery and large dependencies in hot paths.
3. **No threads by default** in browsers (needs cross-origin isolation and atomics); no blocking.
4. **Panics:** install `console_error_panic_hook` in development for readable errors.
5. Test logic natively; test the bindings with `wasm-bindgen-test` in a headless browser or Node.
