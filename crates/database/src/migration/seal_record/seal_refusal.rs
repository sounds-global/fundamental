//! [`SealRefusal`]: a change to a table's encryption that would leave stored values unread.

use fundamental_macros::Error;

/// A change the models make to what a table's encrypted columns hold, or are sealed to, that
/// a migrator refuses against the table's [`SealRecord`](super::SealRecord): applied, no
/// stored value would open, or a ciphertext would be read as the value.
///
/// These are the refusals the SQL generator makes offline with `MIGRATE_025` to
/// `MIGRATE_029`, made where the store keeps no schema snapshot: when the migrator runs.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SealRefusal {
    /// A stored column became encrypted, or stopped being encrypted, under the name it had.
    /// Nothing was applied, and no declaration lets it through: the column is converted in
    /// place (`sealing`, `unsealing`) or through a new column.
    #[error(
        code = "MIGRATE_030",
        message = "{table}: the models change whether a stored column is encrypted: {reason}",
        status = 409
    )]
    Resealed {
        /// The table.
        table: String,
        /// Which column, and how its values move instead.
        reason: String,
    },

    /// A column's sealing in place was ended (`#[model(sealing)]` removed) while it still
    /// holds a plain value. Nothing was applied.
    #[error(
        code = "MIGRATE_031",
        message = "{remaining} value(s) stored in {table}.{column} are still plain text, so \
                   the column cannot become an encrypted one. Seal what is stored with \
                   seal_stored on the repository of its model, until stored_plain answers \
                   zero, then migrate again. Code that still declares the field a plain String \
                   keeps writing plain text: it must be gone first",
        status = 409
    )]
    StillPlain {
        /// The table.
        table: String,
        /// The column.
        column: String,
        /// How many of its values are still plain.
        remaining: u64,
    },

    /// A column's unsealing in place was ended (`#[model(unsealing)]` removed) while it still
    /// holds an envelope. Nothing was applied.
    #[error(
        code = "MIGRATE_032",
        message = "{remaining} value(s) stored in {table}.{column} are still ciphertext, which \
                   a plain field would read as the value. Open what is stored with open_stored \
                   on the repository of its model, until stored_sealed answers zero, then \
                   migrate again. Code that still declares the field encrypted keeps writing \
                   ciphertext: it must be gone first",
        status = 409
    )]
    StillSealed {
        /// The table.
        table: String,
        /// The column.
        column: String,
        /// How many of its values are still envelopes.
        remaining: u64,
    },

    /// What a table's ciphertexts are sealed to changed with no rebinding: a bound column
    /// retired, renamed, added with values or made `unbound`, or the reverse. Nothing was
    /// applied; the rows are rebound first (`#[model(rebinding)]`).
    #[error(
        code = "MIGRATE_033",
        message = "{table}: the models change what stored ciphertexts are sealed to: {reason}",
        status = 409
    )]
    Rebound {
        /// The table.
        table: String,
        /// What changed, and how its rows are rebound.
        reason: String,
    },

    /// A table's rebinding was ended (`#[model(rebinding)]` removed) while a row is still
    /// sealed to the columns before. Nothing was applied.
    #[error(
        code = "MIGRATE_034",
        message = "{remaining} row(s) of {table} hold a value still sealed to the columns \
                   before. Rebind what is stored with rebind on the repository of its model, \
                   until rebind_pending answers zero, then migrate again. Code deployed before \
                   the model was rebinding keeps sealing to the columns before: it must be \
                   gone first",
        status = 409
    )]
    StillBound {
        /// The table.
        table: String,
        /// How many rows hold such a value.
        remaining: u64,
    },

    /// A table that had no record yet declares a column encrypted that holds values which
    /// are no ciphertext: the column was plain. Nothing was recorded or applied.
    #[error(
        code = "MIGRATE_035",
        message = "{remaining} value(s) stored in {table}.{column} are not ciphertext, and the \
                   models declare the column encrypted, so they would not be read. If the \
                   field was a plain String, convert it in place: mark it `sealing`, migrate, \
                   seal what is stored with seal_stored, then remove `sealing`",
        status = 409
    )]
    NotCiphertext {
        /// The table.
        table: String,
        /// The column.
        column: String,
        /// How many of its values are no envelope.
        remaining: u64,
    },
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;

    use super::SealRefusal;

    #[test]
    fn each_refusal_has_its_own_code() {
        let table = || "members".to_owned();
        let column = || "email".to_owned();
        let codes: Vec<&str> = [
            SealRefusal::Resealed {
                table: table(),
                reason: String::new(),
            },
            SealRefusal::StillPlain {
                table: table(),
                column: column(),
                remaining: 1,
            },
            SealRefusal::StillSealed {
                table: table(),
                column: column(),
                remaining: 1,
            },
            SealRefusal::Rebound {
                table: table(),
                reason: String::new(),
            },
            SealRefusal::StillBound {
                table: table(),
                remaining: 1,
            },
            SealRefusal::NotCiphertext {
                table: table(),
                column: column(),
                remaining: 1,
            },
        ]
        .iter()
        .map(|refusal| refusal.error_code())
        .collect();
        assert_eq!(
            codes,
            [
                "MIGRATE_030",
                "MIGRATE_031",
                "MIGRATE_032",
                "MIGRATE_033",
                "MIGRATE_034",
                "MIGRATE_035"
            ]
        );
    }

    #[test]
    fn a_value_left_plain_says_how_many_where_and_what_to_run() {
        let refused = SealRefusal::StillPlain {
            table: "members".to_owned(),
            column: "email".to_owned(),
            remaining: 2,
        };
        assert_eq!(refused.http_status_code(), 409);
        let message = refused.to_string();
        assert!(
            message.contains("2 value(s) stored in members.email are still plain text"),
            "{message}"
        );
        assert!(message.contains("seal_stored"), "{message}");
    }
}
