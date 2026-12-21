# Clean architecture template

Layers as crates, so the compiler enforces the dependency rule.

```text
crates/
  domain/          entities + rules (Isbn checksum, loan limit)      deps: thiserror
  application/     use cases + ports (BookRepository trait)          deps: domain
  infrastructure/  adapters: InMemoryBooks, FileBooks (atomic write) deps: application, domain
  presentation/    CLI binary `library`: parse → use case → render   deps: application, infrastructure
```

```bash
cp -r templates/clean-architecture-template ../my-app && cd ../my-app
cargo test --workspace
cargo run -p presentation -- books.tsv add 978-0-306-40615-7 "Some Title"
cargo run -p presentation -- books.tsv lend 9780306406157 ada
```

Try adding `infrastructure` as a dependency of `domain`: Cargo would allow it, but code review
of a one-line `Cargo.toml` change is far easier than spotting a stray `use` deep in a module.
Use this template when business rules are substantial; for CRUD, a layered single crate is enough
(see `docs/13-architecture`).
