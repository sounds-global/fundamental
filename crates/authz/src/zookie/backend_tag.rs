//! [`BackendTag`]: which storage backend minted a zookie.

use core::fmt;

use serde::{Deserialize, Serialize};

/// The storage backend that produced a [`Zookie`](super::Zookie).
///
/// The serialized names cross a wire and are pinned: they name the API (`sql`, `cql`), not the
/// Rust identifiers or the vendor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum BackendTag {
    /// The relational store, over the PostgreSQL wire.
    #[serde(rename = "sql")]
    SqlDb,
    /// The wide-column store, over the Cassandra wire.
    #[serde(rename = "cql")]
    CqlDb,
    /// The on-device offline store.
    Offline,
    /// The in-memory store an app's tests build their authorizer over.
    Memory,
}

impl BackendTag {
    /// The short code used in a zookie's wire form.
    ///
    /// The letters are opaque and must not be re-lettered: swapping `s` and `c` would silently
    /// swap two meanings.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            BackendTag::SqlDb => "c",
            BackendTag::CqlDb => "s",
            BackendTag::Offline => "o",
            BackendTag::Memory => "m",
        }
    }

    /// Parses a wire code back into a tag.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "c" => Some(BackendTag::SqlDb),
            "s" => Some(BackendTag::CqlDb),
            "o" => Some(BackendTag::Offline),
            "m" => Some(BackendTag::Memory),
            _ => None,
        }
    }
}

impl fmt::Display for BackendTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            BackendTag::SqlDb => "sql",
            BackendTag::CqlDb => "cql",
            BackendTag::Offline => "offline",
            BackendTag::Memory => "memory",
        };
        f.write_str(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_round_trips() {
        for tag in [
            BackendTag::SqlDb,
            BackendTag::CqlDb,
            BackendTag::Offline,
            BackendTag::Memory,
        ] {
            assert_eq!(BackendTag::from_code(tag.code()), Some(tag));
        }
        assert_eq!(BackendTag::from_code("x"), None);
    }

    #[test]
    fn the_existing_codes_are_not_re_lettered() {
        let codes = [
            (BackendTag::SqlDb, "c"),
            (BackendTag::CqlDb, "s"),
            (BackendTag::Offline, "o"),
            (BackendTag::Memory, "m"),
        ];
        for (tag, code) in codes {
            assert_eq!(tag.code(), code, "{tag}");
        }
    }

    #[test]
    fn the_memory_tag_has_its_own_wire_name() {
        assert_eq!(BackendTag::Memory.to_string(), "memory");
        assert_eq!(
            serde_json::to_string(&BackendTag::Memory).expect("serialize"),
            "\"memory\""
        );
    }
}
