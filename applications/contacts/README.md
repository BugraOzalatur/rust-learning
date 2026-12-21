# contacts (beginner)

```bash
cargo run -q -p contacts -- add "Grace Hopper" grace@navy.mil --phone "+1 555 010 0000"
cargo run -q -p contacts -- find hop
cargo run -q -p contacts -- export --spreadsheet-safe > for-excel.csv
```

Concepts: validated newtypes (`Email`, `Phone`) with private fields so every `Contact` is
valid; an explicit state-machine parser (CSV) with line numbers; nested errors with
`#[source]`; all-or-nothing import (validate into a copy, then swap); atomic save
(write temp + rename); spreadsheet formula-injection defence; property test that
`write_record` and `parse` round-trip.

Email validation is intentionally structural, not RFC 5322 complete; see `Email` docs.

Exercises: edit a contact in place; vCard export; fuzzy search (edit distance).
