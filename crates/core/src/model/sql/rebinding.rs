use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The names a table carries while what its ciphertexts are bound to changes
/// (`#[model(rebinding)]`): the id of the binding the rows are moving to, and the check
/// that records the change in the schema.
///
/// A ciphertext is sealed to its table, its column and every bound column of its row. A
/// binding's id stands for the table and the names of those columns; an envelope written
/// under the new binding carries it, which is how the rows still under the old one are
/// counted.
///
/// ```
/// use fundamental_core::model::sql::Rebinding;
///
/// let id = Rebinding::id("members", &["id", "tenant"]);
/// assert_eq!(id.len(), 16);
/// assert_eq!(id, Rebinding::id("members", &["tenant", "id"]), "whatever the order");
/// assert_ne!(id, Rebinding::id("members", &["id"]));
/// let check = Rebinding::check_name(&id);
/// assert_eq!(Rebinding::of_check(&check), Some(id.as_str()));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rebinding;

impl Rebinding {
    /// What the name of the check starts with. No model declares or retires one.
    pub const PREFIX: &'static str = "fundamental_rebinding_";

    /// The condition of the check, which every row passes: it is there to say, in the
    /// schema, that the table's rows are sealed some to the old binding and some to the new.
    pub const EXPRESSION: &'static str = "true";

    /// The id of the binding of `table` to the columns `bound`, in any order: sixteen
    /// hexadecimal digits, the same on every platform.
    #[must_use]
    pub fn id(table: &str, bound: &[&str]) -> String {
        let mut names: Vec<&str> = bound.to_vec();
        names.sort_unstable();
        // FNV-1a over the table and each name, each closed by a byte no name holds.
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for part in core::iter::once(table).chain(names) {
            for byte in part.bytes().chain(core::iter::once(0)) {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        format!("{hash:016x}")
    }

    /// The name of the check a table carries while its rows move to the binding `id`.
    #[must_use]
    pub fn check_name(id: &str) -> String {
        format!("{}{id}", Self::PREFIX)
    }

    /// What an envelope sealed under the binding `id` ends with: its last member, the mark
    /// that says so.
    #[must_use]
    pub fn suffix(id: &str) -> String {
        format!(",\"binding\":\"{id}\"}}")
    }

    /// The regular expression a stored text matches exactly when it ends with
    /// [`suffix`](Self::suffix): what a store counts the rows still under another binding
    /// with.
    #[must_use]
    pub fn pattern(id: &str) -> String {
        format!(",\"binding\":\"{id}\"[}}]$")
    }

    /// The id of the binding the check `name` records a move to, or `None` for any other
    /// check.
    #[must_use]
    pub fn of_check(name: &str) -> Option<&str> {
        name.strip_prefix(Self::PREFIX)
    }
}

#[cfg(test)]
mod tests {
    use super::Rebinding;

    #[test]
    fn an_id_stands_for_the_table_and_the_set_of_its_bound_columns() {
        let id = Rebinding::id("members", &["id", "tenant"]);
        assert_eq!(id.len(), 16);
        assert!(id.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(id, Rebinding::id("members", &["tenant", "id"]));
        for other in [
            Rebinding::id("members", &["id"]),
            Rebinding::id("members", &["id", "tenant", "email"]),
            Rebinding::id("accounts", &["id", "tenant"]),
            Rebinding::id("members", &["idtenant"]),
            Rebinding::id("membersid", &["tenant"]),
        ] {
            assert_ne!(id, other);
        }
    }

    #[test]
    fn the_check_names_the_binding_and_no_other_check_does() {
        let id = Rebinding::id("members", &[]);
        let check = Rebinding::check_name(&id);
        assert_eq!(check.len(), 38);
        assert_eq!(Rebinding::of_check(&check), Some(id.as_str()));
        assert_eq!(Rebinding::of_check("members_kind"), None);
        assert_eq!(Rebinding::of_check("fundamental_sealed_token"), None);
    }
}
