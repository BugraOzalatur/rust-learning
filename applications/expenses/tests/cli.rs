//! End-to-end and property tests.
use expenses::Money;
use proptest::prelude::*;
use std::path::Path;
use std::process::{Command, Output};

fn run(file: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_expenses"))
        .arg("--file")
        .arg(file)
        .args(args)
        .env_remove("EXPENSES_FILE")
        .output()
        .expect("binary runs")
}

#[test]
fn workflow() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("e.json");
    assert!(
        run(&f, &["add", "0.10", "food", "--date", "2024-03-01"])
            .status
            .success()
    );
    assert!(
        run(&f, &["add", "0.20", "Food", "--date", "2024-03-05"])
            .status
            .success()
    );
    assert!(
        run(&f, &["add", "9.99", "books"]).status.success(),
        "date defaults to today"
    );
    let report =
        String::from_utf8_lossy(&run(&f, &["report", "--month", "2024-03"]).stdout).into_owned();
    assert!(report.starts_with("2 expense(s), total 0.30\n"), "{report}");
    assert!(report.contains("  food               0.30"), "{report}");

    let bad_date = run(&f, &["add", "1", "x", "--date", "2023-02-29"]);
    assert!(!bad_date.status.success());
    assert!(String::from_utf8_lossy(&bad_date.stderr).contains("invalid date"));
    let bad_amount = run(&f, &["add", "1.999", "x"]);
    assert!(String::from_utf8_lossy(&bad_amount.stderr).contains("at most 2 decimals"));
    assert!(run(&f, &["rm", "1"]).status.success());
    assert!(!run(&f, &["rm", "1"]).status.success());
}

proptest! {
    #[test]
    fn money_display_parse_round_trip(c in any::<i64>().prop_filter("MIN has no positive", |c| *c != i64::MIN)) {
        let m = Money::from_cents(c);
        prop_assert_eq!(m.to_string().parse::<Money>(), Ok(m));
    }

    #[test]
    fn unix_days_round_trip_through_text(days in -700_000i64..2_900_000) {
        if let Some(d) = expenses::Date::from_unix_days(days) {
            prop_assert_eq!(d.to_string().parse::<expenses::Date>(), Ok(d));
        }
    }
}
