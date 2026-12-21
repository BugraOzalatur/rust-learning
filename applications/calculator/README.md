# calculator (beginner)

Expression calculator with variables and functions.

```bash
cargo run -p calculator --bin calc -- "2 * (3 + 4)"
printf 'r = 2\npi * r ^ 2\n' | cargo run -q -p calculator --bin calc
```

Concepts: enums with data (`Tok`, `Expr`), `Box` for recursive types, recursive descent,
`Peekable<CharIndices>`, typed errors with positions (`thiserror`), bounded recursion
(`MAX_DEPTH`) against stack-overflow input, NaN/infinity checks, property tests.

Exercises: add multi-argument functions (`max(a, b)`); add `!` factorial; print a caret
under the error position.
