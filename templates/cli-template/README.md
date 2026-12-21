# my-cli (CLI template)

A reusable starting point for a command-line tool. The sample tool is a tiny `wc`.

```bash
cp -r templates/cli-template ../my-cli && cd ../my-cli
cargo run -- Cargo.toml                 # text output
cargo run -- --format json Cargo.toml
echo "a b" | cargo run                  # stdin
cargo test                              # unit + end-to-end tests
```

| Item | Why |
|---|---|
| Thin `main.rs`, logic in `lib.rs` | Logic is testable without spawning processes |
| `clap` derive, `env = "MY_CLI_FORMAT"` | `--help`/`--version` for free; config from env |
| `anyhow` + `.context(..)` | Error messages name the file that failed |
| `ExitCode` with distinct codes (66 input missing, 74 I/O, 1 other) | Scripts can react to failure kinds |
| Streaming `count` over `impl Read` | Constant memory; works for files and stdin |
| `tests/cli.rs` using `CARGO_BIN_EXE_*` | End-to-end tests of the real binary, std only |
| `Cli::command().debug_assert()` | Catches clap definition mistakes in tests |

Larger reference: `applications/todo-cli` in the handbook repository.
