//! Tests for `#[derive(RedactedDebug)]`. Proc macros are tested from another crate.

use macros_examples::RedactedDebug;

#[derive(RedactedDebug)]
struct Credentials {
    user: String,
    #[redact]
    password: String,
    #[redact]
    api_token: Option<String>,
    retries: u8,
}

#[derive(RedactedDebug)]
struct Token(#[redact] String, u32);

#[derive(RedactedDebug)]
struct Unit;

#[derive(RedactedDebug)]
struct Wrapper<T: std::fmt::Debug> {
    visible: T,
    #[redact]
    hidden: T,
}

#[test]
fn secrets_never_appear_in_debug_output() {
    let c = Credentials {
        user: "ada".into(),
        password: "hunter2".into(),
        api_token: Some("tok_live_example".into()),
        retries: 3,
    };
    let s = format!("{c:?}");
    assert_eq!(
        s,
        r#"Credentials { user: "ada", password: <redacted>, api_token: <redacted>, retries: 3 }"#
    );
    // The secrets are still stored: only their Debug output is hidden. (Reading them here also
    // keeps `dead_code` quiet: rustc ignores std's `#[derive(Debug)]` when deciding whether a field is
    // used, but a custom derive's generated code does not get that exemption.)
    assert_eq!(c.password, "hunter2");
    assert_eq!(c.api_token.as_deref(), Some("tok_live_example"));
    let pretty = format!("{c:#?}");
    assert!(!pretty.contains("hunter2") && !pretty.contains("tok_live"));
    assert!(
        pretty.contains("    password: <redacted>,"),
        "alternate formatting still works:\n{pretty}"
    );
}

#[test]
fn tuple_unit_and_generic_structs() {
    let t = Token("secret".into(), 7);
    assert_eq!(format!("{t:?}"), "Token(<redacted>, 7)");
    assert_eq!(t.0, "secret");
    assert_eq!(format!("{Unit:?}"), "Unit");
    let w = Wrapper {
        visible: 1,
        hidden: 2,
    };
    assert_eq!(
        format!("{w:?}"),
        "Wrapper { visible: 1, hidden: <redacted> }"
    );
    assert_eq!(w.hidden, 2);
}
