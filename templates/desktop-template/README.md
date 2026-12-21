# my-desktop (desktop GUI template)

egui/eframe 0.38: a small task list. Cross-platform (macOS, Windows, Linux), one binary,
GPU-rendered immediate-mode UI.

```bash
cp -r templates/desktop-template ../my-desktop && cd ../my-desktop
cargo test            # state logic (no window needed)
cargo run --release   # opens the window
```

| Item | Why |
|---|---|
| `state.rs` has no GUI types | All behaviour is unit-tested headlessly |
| UI collects `Action`s, applies them after drawing | No mutation while iterating; simple borrows |
| Validation in `State::submit` | UI only displays `state.error` |
| `rust-version = "1.95"` | Required by eframe 0.38 |
| Linux CI installs X11/Wayland/GL dev packages | Needed to build eframe's native backends |

Alternatives: **Tauri** (web UI + Rust backend, small bundles), **Slint** (declarative, also
embedded), **iced** (Elm architecture), **Dioxus** (React-like). See `docs/23-desktop-development`.
Packaging (app bundles, installers, code signing) is not covered by this template.
