//! `next_after` agrees with a brute-force minute-by-minute scan.
use proptest::prelude::*;
use scheduler::Cron;

fn field(max: u32) -> impl Strategy<Value = String> {
    prop_oneof![
        Just("*".to_owned()),
        (0..=max).prop_map(|n| n.to_string()),
        (1..=max.min(30)).prop_map(|s| format!("*/{s}")),
        (0..=max, 0..=max).prop_map(|(a, b)| format!("{}-{}", a.min(b), a.max(b))),
    ]
}

proptest! {
    #[test]
    fn next_after_is_the_first_match(m in field(59), h in field(23), dow in prop_oneof![Just("*".to_owned()), (0u32..=6).prop_map(|d| d.to_string())],
                                     start in 1_700_000_000i64..1_900_000_000) {
        let expr = format!("{m} {h} * * {dow}");
        let c = Cron::parse(&expr).unwrap();
        // Day-of-month and month are `*`, so a match exists within 8 days: brute force is cheap.
        let next = c.next_after(start).expect("fires weekly at least");
        prop_assert!(next > start && next % 60 == 0 && c.matches(next), "{expr}: {next}");
        let mut t = (start / 60 + 1) * 60;
        while t < next {
            prop_assert!(!c.matches(t), "{expr}: {t} matches before {next}");
            t += 60;
        }
    }
}
