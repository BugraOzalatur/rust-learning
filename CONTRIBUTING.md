# Contributing

1. Read [AGENTS.md](AGENTS.md); its rules apply to humans too.
2. Pick a `TODO` from [TASKS.md](TASKS.md), set it to `IN_PROGRESS`, and add your name or a note.
3. Code first, docs second: put examples in a crate with tests, then include them in `docs/` via
   `// ANCHOR: name` / `// ANCHOR_END: name` and mdBook `{{#include path:name}}`.
4. Follow [docs/36-reference/documentation-template.md](docs/36-reference/documentation-template.md).
5. Run the quality gate in AGENTS.md. Paste the commands and results into your PR and add them to
   `VERIFICATION.md`.
6. Update `COVERAGE_MATRIX.md`, `TASKS.md` (`IMPLEMENTED`, or `VERIFIED` once the gate passed),
   and `CHANGELOG.md`.

## Adding a crate to the workspace

- Put it under the matching top-level directory and add it to `[workspace] members`.
- Inherit `version`, `edition`, `rust-version`, `license` and `publish` from `[workspace.package]`,
  and add `[lints] workspace = true`.
- Shared dependencies go in `[workspace.dependencies]`, with versions taken from `cargo info`.
- Crates that don't build on stable host targets (embedded, wasm, nightly) get their own workspace
  and their own CI job instead.

## Commit messages

Conventional Commits (`feat:`, `fix:`, `docs:`, `test:`, `chore:`), in the imperative mood.
