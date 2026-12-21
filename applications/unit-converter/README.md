# unit-converter (beginner)

```bash
cargo run -q -p unit-converter --bin convert -- 10 km to mi     # 10 km = 6.213712 mi
cargo run -q -p unit-converter --bin convert -- --list
```

Concepts: a `const` table of `&'static` data instead of a giant `match`, enums for
dimensions, affine vs linear conversions (temperature), slice patterns
(`let [a, b, c, d] = parts.as_slice() else { .. }`), a result type that borrows from the
input (`Conversion<'a>`), floating-point comparison with a tolerance, round-trip tests over
every unit pair.

Exercises: add area/volume units; accept `10km` without a space; derive units from SI
prefixes instead of listing them.
