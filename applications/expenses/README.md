# expenses (beginner)

```bash
cargo run -q -p expenses -- add 12.50 food --note lunch
cargo run -q -p expenses -- add 800 rent --date 2024-03-01
cargo run -q -p expenses -- report --month 2024-03
```

Concepts: **money as integer cents** (`0.10 + 0.20 == 0.30` exactly; `checked_add` instead
of silent overflow); validated `Date` with leap-year rules and `#[serde(try_from)]` so a
corrupt file can't produce an invalid date; computing today's date from `SystemTime`
(Hinnant's algorithm, UTC); `FromStr` types used directly as clap arguments;
`BTreeMap` for sorted reports; `Display` that honours `{:>10}` via `Formatter::pad`;
atomic saves.

Exercises: monthly budgets with warnings; CSV export (reuse the contacts CSV writer);
multiple currencies (a `Currency` field and no implicit conversion).
