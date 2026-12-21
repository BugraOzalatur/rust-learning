//! Declarative macros, from simple to tricky.

// ANCHOR: hash_map
/// Builds a `HashMap` from `key => value` pairs, pre-sized to the number of
/// pairs. A trailing comma is allowed.
///
/// ```
/// let m = macros_examples::hash_map! { "a" => 1, "b" => 2, };
/// assert_eq!(m["b"], 2);
/// let empty: std::collections::HashMap<u8, u8> = macros_examples::hash_map! {};
/// assert!(empty.is_empty());
/// ```
#[macro_export]
macro_rules! hash_map {
    ($($key:expr => $value:expr),* $(,)?) => {{
        // `$crate::count!` resolves even when the caller hasn't imported `count`.
        let mut map = ::std::collections::HashMap::with_capacity($crate::count!($($key)*));
        $( map.insert($key, $value); )*
        map
    }};
}

/// Counts token trees at compile time: `count!(a b c) == 3`. Produces a sum of
/// `1usize`s, so the result is a constant expression.
///
/// ```
/// const N: usize = macros_examples::count!(x y z);
/// assert_eq!(N, 3);
/// ```
#[macro_export]
macro_rules! count {
    () => { 0usize };
    ($head:tt $($tail:tt)*) => { 1usize + $crate::count!($($tail)*) };
}
// ANCHOR_END: hash_map

// ANCHOR: newtype
/// Declares a validated newtype: private field, fallible constructor,
/// `as_inner`, `Display`, and `TryFrom`. This removes boilerplate that
/// otherwise gets copied (and drifts) across many types.
///
/// ```
/// macros_examples::validated_newtype! {
///     /// A TCP port that is not zero.
///     pub struct Port(u16) where |p: &u16| *p != 0, "port must be non-zero";
/// }
/// assert!(Port::new(0).is_err());
/// assert_eq!(Port::new(8080).unwrap().to_string(), "8080");
/// ```
#[macro_export]
macro_rules! validated_newtype {
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident($inner:ty) where $check:expr, $msg:literal;
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        $vis struct $name($inner);

        impl $name {
            /// Validates and wraps the value.
            ///
            /// # Errors
            /// Returns the validation message if the check fails.
            $vis fn new(value: $inner) -> ::core::result::Result<Self, &'static str> {
                let check: fn(&$inner) -> bool = $check;
                if check(&value) { Ok(Self(value)) } else { Err($msg) }
            }

            /// Borrows the validated value.
            #[must_use]
            $vis fn as_inner(&self) -> &$inner {
                &self.0
            }
        }

        impl ::core::fmt::Display for $name {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                ::core::fmt::Display::fmt(&self.0, f)
            }
        }

        impl ::core::convert::TryFrom<$inner> for $name {
            type Error = &'static str;
            fn try_from(value: $inner) -> ::core::result::Result<Self, Self::Error> {
                Self::new(value)
            }
        }
    };
}
// ANCHOR_END: newtype

// ANCHOR: ensure
/// Returns early with an error if a condition is false, like `assert!` but
/// for `Result`-returning functions. (This is `anyhow::ensure!` in miniature.)
///
/// ```
/// fn check(age: u8) -> Result<(), String> {
///     macros_examples::ensure!(age >= 18, "age {} is under 18", age);
///     Ok(())
/// }
/// assert_eq!(check(17), Err("age 17 is under 18".to_string()));
/// assert!(check(30).is_ok());
/// ```
#[macro_export]
macro_rules! ensure {
    ($cond:expr, $($fmt:tt)+) => {
        if !$cond {
            return ::core::result::Result::Err(::core::convert::From::from(::std::format!($($fmt)+)));
        }
    };
}
// ANCHOR_END: ensure

// ANCHOR: hygiene
/// Shows hygiene: the macro's `tmp` can't clash with a caller's `tmp`.
#[macro_export]
macro_rules! swap_values {
    ($a:expr, $b:expr) => {{
        let tmp = $a; // macro-internal `tmp`, invisible to the caller
        $a = $b;
        $b = tmp;
    }};
}
// ANCHOR_END: hygiene

#[cfg(test)]
mod tests {
    #[test]
    fn hash_map_presizes_and_inserts() {
        let m = hash_map! { 1 => "one", 2 => "two", 3 => "three" };
        assert_eq!(m.len(), 3);
        assert!(m.capacity() >= 3);
        assert_eq!(m[&2], "two");
    }

    #[test]
    fn count_is_a_constant() {
        const N: usize = count!(a b c d e);
        let arr = [0u8; N];
        assert_eq!(arr.len(), 5);
        assert_eq!(count!(), 0);
        assert_eq!(count!((nested tokens) [count] {as one}), 3);
    }

    #[test]
    fn expressions_are_evaluated_once() {
        let mut calls = 0;
        let mut next = || {
            calls += 1;
            calls
        };
        let m = hash_map! { next() => "x" };
        assert_eq!(m.len(), 1);
        assert_eq!(calls, 1);
    }

    validated_newtype! {
        /// Non-empty username, max 32 bytes.
        struct Username(String) where |s: &String| !s.is_empty() && s.len() <= 32, "invalid username";
    }

    #[test]
    fn validated_newtype_generates_a_checked_type() {
        assert_eq!(Username::new(String::new()), Err("invalid username"));
        assert!(Username::try_from("x".repeat(33)).is_err());
        let u = Username::new("ada".into()).expect("valid");
        assert_eq!(u.as_inner(), "ada");
        assert_eq!(format!("{u}"), "ada");
    }

    #[test]
    fn ensure_converts_into_the_function_error_type() {
        #[derive(Debug, PartialEq)]
        struct MyError(String);
        impl From<String> for MyError {
            fn from(s: String) -> Self {
                Self(s)
            }
        }
        fn f(x: i32) -> Result<i32, MyError> {
            ensure!(x > 0, "x must be positive, got {x}");
            Ok(x * 2)
        }
        assert_eq!(f(2), Ok(4));
        assert_eq!(f(-1), Err(MyError("x must be positive, got -1".into())));
    }

    #[test]
    fn hygiene_prevents_name_capture() {
        let mut tmp = 1; // same name as the macro's internal variable
        let mut other = 2;
        swap_values!(tmp, other);
        assert_eq!((tmp, other), (2, 1));
    }
}
