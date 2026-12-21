//! `Borrow` for map keys, and the Eq/Hash/Ord consistency rules that come with it.

use std::borrow::Borrow;
use std::hash::{Hash, Hasher};

// ANCHOR: borrow
/// An owned, validated key. Implementing `Borrow<str>` lets a
/// `HashMap<UserId, _>` be queried with a plain `&str`: no allocation per lookup.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UserId(String);

impl UserId {
    /// Lowercase ASCII letters, digits and `-` only.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        (!s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
        .then(|| Self(s.to_owned()))
    }
}

/// **Contract:** `Borrow<str>` requires that `Eq`, `Hash` and `Ord` on `UserId` agree with
/// those on the borrowed `str`. The derives above compare and hash the inner `String`
/// exactly as `str` does, so the contract holds.
impl Borrow<str> for UserId {
    fn borrow(&self) -> &str {
        &self.0
    }
}
// ANCHOR_END: borrow

// ANCHOR: case_insensitive
/// A case-insensitive name. `Eq` and `Hash` must agree: `a == b` implies
/// `hash(a) == hash(b)`. Here both ignore ASCII case.
///
/// This type must **not** implement `Borrow<str>`: `"Ada" == "ada"` would be true
/// for the key but false for `str`, which breaks the contract. Map lookups would then
/// silently fail for some inputs.
#[derive(Debug, Clone)]
pub struct CaseInsensitive(pub String);

impl PartialEq for CaseInsensitive {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }
}

impl Eq for CaseInsensitive {}

impl Hash for CaseInsensitive {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for b in self.0.bytes() {
            state.write_u8(b.to_ascii_lowercase());
        }
        state.write_u8(0xff); // terminator, as `str`'s Hash does, so ("ab","c") ≠ ("a","bc") in tuples
    }
}
// ANCHOR_END: case_insensitive

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashMap, HashSet};
    use std::hash::BuildHasher;

    #[test]
    fn lookup_by_str_without_allocating() {
        let mut m = HashMap::new();
        m.insert(UserId::parse("ada").expect("valid"), 1);
        assert_eq!(m.get("ada"), Some(&1)); // &str query against UserId keys
        assert_eq!(m.get("bob"), None);
        let mut b = BTreeMap::new();
        b.insert(UserId::parse("x-1").expect("valid"), ());
        assert!(b.contains_key("x-1"));
        assert!(UserId::parse("Ada").is_none());
    }

    #[test]
    fn eq_and_hash_are_consistent() {
        let s = std::collections::hash_map::RandomState::new();
        let a = CaseInsensitive("Ada".into());
        let b = CaseInsensitive("aDA".into());
        assert_eq!(a, b);
        assert_eq!(s.hash_one(&a), s.hash_one(&b));
        let set: HashSet<_> = [a, b, CaseInsensitive("bob".into())].into_iter().collect();
        assert_eq!(set.len(), 2);
    }
}
