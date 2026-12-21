# Desktop Applications

## Options

Versions from `cargo info` on 2026-12-13; *used here* means compiled and tested in this repository, otherwise listed for orientation only.

| Crate | Version | Approach | Status |
|---|---|---|---|
| `eframe` / `egui` | 0.38.0 | Immediate-mode GUI, pure Rust, simple to start | *used here* (`desktop-template`, window launched on macOS) |
| `tauri` | 2.13.1 stable (3.0 in alpha) | Web frontend in the OS webview + Rust backend; small bundles | orientation |
| `slint` | 1.19.1 | Declarative UI language, also for embedded displays | orientation |
| `iced` | 0.14.0 | Elm-architecture, retained mode | orientation |

Choosing: egui for tools, editors and internal apps where development speed matters more than a
native look. Tauri when the team has web UI skills or needs rich styling. Slint for declarative
UIs and embedded displays. iced for an Elm-style architecture in pure Rust.

## The template

[`templates/desktop-template`](../../templates/desktop-template) separates **state and logic**
(plain Rust, unit-tested without a window) from the **UI layer** (egui code that only reads state
and emits events). The same split works in every framework: business logic must not depend on
the GUI toolkit. It requires Rust ≥ 1.95 (egui's MSRV), so it's a standalone workspace.

## Engineering rules

1. **Never block the UI thread.** File I/O, network and heavy computation go to a worker thread
   or an async runtime; results come back through a channel, polled each frame.
2. Keep state serializable (serde) for persistence and undo.
3. Platform integration (file dialogs, tray, notifications): use maintained crates like `rfd`, or
   the framework's APIs. Test on every target OS.
4. Distribution: code signing and notarization (macOS), installers (Windows). Tauri and
   `cargo-bundle`/`cargo-packager` automate parts of it. **Not verified in this repository.**

## Limitations of this coverage

Only egui was built and launched here. Accessibility, high-DPI behaviour, packaging and signing
weren't tested.
