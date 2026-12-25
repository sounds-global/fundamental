//! [`MigrationFile`]: one forward-only migration, as its `.up.tql` file holds it.

use fundamental_db::migration::SafetyTier;

use super::parse_schema::without_comments;
use super::{MigrationStep, TypeqlMigrationError};

/// The first line of a file the generator wrote.
pub(crate) const GENERATED_HEADER: &str = "# Generated from the models by `fun migrate generate`.";

/// One migration: a name and the TypeQL queries it runs, in order, in one schema transaction.
///
/// The text is plain TypeQL: queries one after another, each ending in `;`, with `#` comment
/// lines between them. A generated file holds one schema query per statement; one written by
/// hand may also hold data queries (`match … insert …;`), which a schema transaction runs
/// too.
///
/// ```
/// use fundamental_typeql::migration::MigrationFile;
///
/// let file = MigrationFile::new(
///     "0002_nickname",
///     "# why\ndefine attribute nickname, value string;\ndefine person owns nickname @card(0..1);\n",
/// )?;
/// assert_eq!(file.statements().len(), 2);
/// assert_eq!(file.statements()[1], "define person owns nickname @card(0..1);");
/// // A comment is not part of what is applied, so rewording it changes no checksum.
/// let reworded = MigrationFile::new("0002_nickname", file.text().replace("why", "because"))?;
/// assert_eq!(file.checksum(), reworded.checksum());
/// # Ok::<(), fundamental_typeql::migration::TypeqlMigrationError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationFile {
    name: String,
    text: String,
    statements: Vec<String>,
    checksum: String,
}

impl MigrationFile {
    /// The migration `name` holding `text`.
    ///
    /// # Errors
    /// [`TypeqlMigrationError::UnsafeName`] when `name` holds something other than ASCII
    /// letters, digits, `.`, `_` and `-`, and [`TypeqlMigrationError::Unparsable`] when
    /// `text` is not a sequence of TypeQL queries.
    pub fn new(
        name: impl Into<String>,
        text: impl Into<String>,
    ) -> Result<Self, TypeqlMigrationError> {
        let (name, text) = (name.into(), text.into());
        if !is_safe_name(&name) {
            return Err(TypeqlMigrationError::UnsafeName { name });
        }
        let statements =
            split_statements(&text).map_err(|reason| TypeqlMigrationError::Unparsable {
                reason: format!("migration `{name}`: {reason}"),
            })?;
        let checksum = checksum_of(&statements);
        Ok(Self {
            name,
            text,
            statements,
            checksum,
        })
    }

    /// The file the generator writes for `steps`: its header, then each step's query, with a
    /// comment above every step that is not safe saying why.
    pub(crate) fn generated_text(steps: &[MigrationStep]) -> String {
        let mut text = format!("{GENERATED_HEADER}\n");
        for step in steps {
            text.push('\n');
            match step.safety() {
                SafetyTier::Safe => {}
                SafetyTier::Review => {
                    text.push_str(
                        "# review: the data stored may refuse this, or queries must follow it.\n",
                    );
                }
                SafetyTier::Destructive => {
                    text.push_str(
                        "# destructive: refused while instances exist; delete them first.\n",
                    );
                }
            }
            text.push_str(step.statement());
            text.push('\n');
        }
        text
    }

    /// The migration's name: its file's name without `.up.tql`, such as `0001_init`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The file's whole text, comments included.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The queries it runs, in order, each without the comments around it.
    #[must_use]
    pub fn statements(&self) -> &[String] {
        &self.statements
    }

    /// Lowercase hex of BLAKE3 over the statements, each followed by a zero byte. Recorded
    /// when the migration is applied, so a file edited afterwards is a named error. Comments
    /// are not hashed; any other edit, reformatting included, is a change.
    #[must_use]
    pub fn checksum(&self) -> &str {
        &self.checksum
    }
}

/// Whether `name` is safe as a file name and a ledger key.
pub(crate) fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// The queries of `text`, split by the TypeQL parser; the refusal is the parser's own.
fn split_statements(text: &str) -> Result<Vec<String>, String> {
    let body = without_comments(text);
    let mut rest = body.as_str();
    let mut statements = Vec::new();
    while !rest.trim().is_empty() {
        let (_, end) = typeql::parse_query_from(rest).map_err(|error| error.to_string())?;
        let (statement, after) = rest
            .split_at_checked(end)
            .filter(|(statement, _)| !statement.trim().is_empty())
            .ok_or_else(|| "a query has no end".to_owned())?;
        statements.push(statement.trim().to_owned());
        rest = after;
    }
    Ok(statements)
}

fn checksum_of(statements: &[String]) -> String {
    let mut hasher = blake3::Hasher::new();
    for statement in statements {
        hasher.update(statement.as_bytes());
        // Injective: the separator cannot occur inside a statement.
        hasher.update(b"\0");
    }
    hasher.finalize().to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_schema_query_is_one_statement() {
        let file = MigrationFile::new(
            "0001_init",
            "define attribute name, value string;\n\
             redefine person owns name @card(0..2);\n\n\
             undefine owns nick from person;\n\
             redefine person label human;\n",
        )
        .expect("read");
        assert_eq!(
            file.statements(),
            [
                "define attribute name, value string;",
                "redefine person owns name @card(0..2);",
                "undefine owns nick from person;",
                "redefine person label human;",
            ]
        );
    }

    #[test]
    fn a_name_that_could_leave_its_directory_is_refused() {
        for name in ["", "../x", "a b", "a/b", "é"] {
            let refused = MigrationFile::new(name, "").expect_err("refused");
            assert!(
                matches!(&refused, TypeqlMigrationError::UnsafeName { name: n } if n == name),
                "{refused:?}"
            );
            assert_eq!(
                fundamental_core::Error::error_code(&refused),
                "TYPEQL_MIG_008"
            );
        }
    }

    #[test]
    fn text_that_is_not_typeql_is_refused_naming_the_migration() {
        let refused = MigrationFile::new("0001_x", "defin entity person;").expect_err("refused");
        assert!(
            matches!(&refused, TypeqlMigrationError::Unparsable { reason } if reason.contains("0001_x")),
            "{refused:?}"
        );
    }

    #[test]
    fn an_edited_statement_changes_the_checksum_and_a_comment_does_not() {
        let file = MigrationFile::new("m", "# a\ndefine entity person;\n").expect("read");
        let commented = MigrationFile::new("m", "# b\n\ndefine entity person;").expect("read");
        let edited = MigrationFile::new("m", "define entity  person;").expect("read");
        assert_eq!(file.checksum(), commented.checksum());
        assert_ne!(file.checksum(), edited.checksum());
        assert_eq!(file.checksum().len(), 64);
    }

    #[test]
    fn two_statements_do_not_hash_as_one() {
        let two = MigrationFile::new("m", "define entity a;\ndefine entity b;").expect("read");
        let one = MigrationFile::new("m", "define entity a; entity b;").expect("read");
        assert_eq!(two.statements().len(), 2);
        assert_eq!(one.statements().len(), 1);
        assert_ne!(two.checksum(), one.checksum());
    }

    #[test]
    fn an_empty_file_has_no_statement() {
        let empty = MigrationFile::new("m", "# nothing\n").expect("read");
        assert!(empty.statements().is_empty());
    }

    #[test]
    fn a_generated_file_says_which_steps_are_not_safe() {
        let text = MigrationFile::generated_text(&[
            MigrationStep::safe("define entity a;".to_owned()),
            MigrationStep::destructive("undefine b;".to_owned()),
        ]);
        assert_eq!(
            text,
            "# Generated from the models by `fun migrate generate`.\n\n\
             define entity a;\n\n\
             # destructive: refused while instances exist; delete them first.\n\
             undefine b;\n"
        );
    }
}
