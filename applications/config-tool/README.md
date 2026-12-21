# config-tool (intermediate)

```bash
cargo run -q -p config-tool --bin cfg -- show
APP_SERVER__PORT=9000 cargo run -q -p config-tool --bin cfg -- -s log.level=debug show
cargo run -q -p config-tool --bin cfg -- -s server.prot=1 check   # exit 78, "did you mean `server.port`?"
```

Precedence: defaults < TOML file < `APP_*` env (`__` = nesting) < `--set key=value`.

| Design point | Why |
|---|---|
| Merge untyped `toml::Table` layers, deserialize once | Partial layers (a file with one key) don't need `Option` everywhere in the typed struct |
| Provenance map (key → source) | "Where did this value come from?" is the first question in every config incident |
| Collect *all* problems; unknown keys get edit-distance suggestions | One failed deploy shows every mistake; typos in env var names are caught instead of silently ignored |
| `deny_unknown_fields` + explicit unknown-key check | Defence in depth; the explicit check knows the source |
| Secrets redacted in `show`, in errors, and `get` needs `--reveal` | Config dumps end up in logs and tickets |
| Exit code 78 (`EX_CONFIG`) | Lets supervisors distinguish bad config from crashes |
| Env passed in as an iterator | Tests never touch the real process environment |

Alternatives in real projects: `figment` or `config` crates (same layering idea, more formats).
Limitation: only two-level keys (`section.field`) are supported by the type checker.
