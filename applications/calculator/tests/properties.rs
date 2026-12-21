//! Property tests: the calculator agrees with Rust arithmetic and never panics.

use proptest::prelude::*;

proptest! {
    #[test]
    fn addition_matches_rust(a in -1e6f64..1e6, b in -1e6f64..1e6) {
        let expr = format!("({a}) + ({b})");
        prop_assert_eq!(calculator::eval(&expr), Ok(a + b));
    }

    #[test]
    fn never_panics_on_arbitrary_input(s in "[0-9a-z+*/%^().= -]{0,40}") {
        let _ = calculator::eval(&s); // result irrelevant: only "no panic" is asserted
    }
}
