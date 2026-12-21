//! Integration tests use only the public API, as a downstream crate would.

use my_lib::{Slug, SlugError};

#[test]
fn parse_and_display() {
    let s = Slug::parse("Hello World").expect("valid");
    assert_eq!(s.to_string(), "hello-world");
    assert!(matches!(Slug::parse("---"), Err(SlugError::Empty)));
}

#[cfg(feature = "serde")]
#[test]
fn serde_round_trip_rejects_non_canonical() {
    let s = Slug::parse("a b").expect("valid");
    let json = serde_json::to_string(&s).expect("serialize");
    assert_eq!(json, "\"a-b\"");
    assert_eq!(serde_json::from_str::<Slug>(&json).expect("deserialize"), s);
    assert!(serde_json::from_str::<Slug>("\"A B\"").is_err());
}
