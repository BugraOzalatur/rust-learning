//! Deterministic synthetic sales data for tests and benchmarks.

use std::io::{self, Write};

/// xorshift64*: fast, deterministic, good enough for test data (not for anything else).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// Seeded generator (a zero seed is remapped).
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }
    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in `0..n` (slightly biased for huge `n`; irrelevant here).
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n.max(1)
    }
}

/// Region names used by [`write_sales`].
pub const REGIONS: [&str; 8] = [
    "north", "south", "east", "west", "central", "coastal", "alpine", "islands",
];

/// Writes `rows` sales records: `id,region,product,qty,price,day`. Every `bad_every`-th row
/// (if non-zero) is malformed in one of three ways: a non-numeric quantity, a missing price, or a
/// wrong field count. Returns the number of malformed rows written.
///
/// # Errors
/// I/O errors from `w`.
pub fn write_sales(
    w: &mut impl Write,
    rows: u64,
    ndjson: bool,
    bad_every: u64,
    seed: u64,
) -> io::Result<u64> {
    let mut rng = Rng::new(seed);
    let mut bad = 0;
    if !ndjson {
        writeln!(w, "id,region,product,qty,price,day")?;
    }
    for id in 1..=rows {
        let region = REGIONS[usize::try_from(rng.below(8)).unwrap_or(0)];
        let product = rng.below(1000);
        let qty = 1 + rng.below(20);
        let cents = 50 + rng.below(50_000);
        let day = 1 + rng.below(28);
        let corrupt = bad_every > 0 && id % bad_every == 0;
        let kind = id / bad_every.max(1) % 3;
        if corrupt {
            bad += 1;
        }
        if ndjson {
            match (corrupt, kind) {
                (true, 0) => writeln!(
                    w,
                    r#"{{"id":{id},"region":"{region}","product":"p{product:04}","qty":"many","price":{}.{:02},"day":"2026-01-{day:02}"}}"#,
                    cents / 100,
                    cents % 100
                )?,
                (true, 1) => writeln!(
                    w,
                    r#"{{"id":{id},"region":"{region}","product":"p{product:04}","qty":{qty},"day":"2026-01-{day:02}"}}"#
                )?,
                (true, _) => writeln!(w, r#"{{"id":{id},"region":"{region}""#)?, // truncated line
                _ => writeln!(
                    w,
                    r#"{{"id":{id},"region":"{region}","product":"p{product:04}","qty":{qty},"price":{}.{:02},"day":"2026-01-{day:02}"}}"#,
                    cents / 100,
                    cents % 100
                )?,
            }
        } else {
            match (corrupt, kind) {
                (true, 0) => writeln!(
                    w,
                    "{id},{region},p{product:04},many,{}.{:02},2026-01-{day:02}",
                    cents / 100,
                    cents % 100
                )?,
                (true, 1) => writeln!(w, "{id},{region},p{product:04},{qty},,2026-01-{day:02}")?,
                (true, _) => writeln!(w, "{id},{region},p{product:04}")?,
                _ => writeln!(
                    w,
                    "{id},{region},p{product:04},{qty},{}.{:02},2026-01-{day:02}",
                    cents / 100,
                    cents % 100
                )?,
            }
        }
    }
    Ok(bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generator_is_deterministic_and_counts_bad_rows() {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        assert_eq!(write_sales(&mut a, 100, false, 10, 7).expect("write"), 10);
        write_sales(&mut b, 100, false, 10, 7).expect("write");
        assert_eq!(a, b);
        let text = String::from_utf8(a).expect("utf8");
        assert_eq!(text.lines().count(), 101);
        assert!(text.contains(",many,"));
    }
}
