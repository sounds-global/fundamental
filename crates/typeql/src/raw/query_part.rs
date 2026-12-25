//! [`QueryPart`]: one piece of a query's text, as `typeql!` hands it over.

use std::borrow::Cow;

use fundamental_core::model::typeql::{SoftDelete, check_label};

use crate::TypeqlError;
use crate::deleted::Deleted;

/// One piece of the text of a [`TypedQuery`](crate::TypedQuery).
///
/// `typeql!` splits a query at every `{Type}`, `{Type::field}`, `{Type::alive($v)}` and
/// `{Type::deleted($v)}`: what was written is [`Text`](Self::Text), what a model declares is a
/// [`Label`](Self::Label), checked before it becomes text, and what a model's soft delete asks
/// of a variable is [`Alive`](Self::Alive) or [`Deleted`](Self::Deleted), written as a typed
/// query writes it.
///
/// ```
/// use fundamental_core::model::typeql::SoftDelete;
/// use fundamental_typeql::{QueryPart, TypedQuery};
///
/// let authorship = SoftDelete {
///     own: Some("authorship-deleted-at"),
///     players: &[Some("author-deleted-at"), None],
///     inherited: None,
/// };
/// let query: TypedQuery = TypedQuery::from_parts(&[
///     QueryPart::Text("match $w isa "),
///     QueryPart::Label("authorship"),
///     QueryPart::Text("; "),
///     QueryPart::Alive {
///         variable: "w",
///         model: "authorship",
///         soft_delete: authorship,
///     },
///     QueryPart::Text(";"),
/// ]);
///
/// assert_eq!(
///     query.body(),
///     "match $w isa authorship; not { $w has authorship-deleted-at $_; }; \
///      not { $w links ($d_w); $d_w has author-deleted-at $_; };"
/// );
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryPart<'a> {
    /// TypeQL as it was written, checked by the grammar when the macro expanded.
    Text(&'a str),
    /// The label of a type, a role or a function, as a model declares it.
    Label(&'a str),
    /// What keeps `$variable` when the instance of `model` it stands for is not soft-deleted:
    /// the statements a typed query hides the deleted by, without the last `;`. A relation is
    /// hidden with any of its players, in a variable `$d_<variable>` that stays inside its
    /// `not`.
    Alive {
        /// The variable, written without its `$`.
        variable: &'a str,
        /// The label of the model's type, which a refusal names.
        model: &'static str,
        /// How the model's instances are soft-deleted.
        soft_delete: SoftDelete,
    },
    /// What keeps `$variable` when the instance of `model` it stands for is itself
    /// soft-deleted: the statement `only_deleted()` asks with, without its `;`. A relation
    /// that is only hidden by a deleted player is not one.
    Deleted {
        /// The variable, written without its `$`.
        variable: &'a str,
        /// The label of the model's type, which a refusal names.
        model: &'static str,
        /// How the model's instances are soft-deleted.
        soft_delete: SoftDelete,
    },
}

impl<'a> QueryPart<'a> {
    /// The text the part stands for.
    ///
    /// # Errors
    /// Why the part cannot be written: a label that cannot be one, a variable that cannot be
    /// named, or a model with nothing that marks or hides its instances.
    pub(crate) fn written(&self) -> Result<Cow<'a, str>, String> {
        match *self {
            Self::Text(written) => Ok(Cow::Borrowed(written)),
            Self::Label(label) => match check_label(label) {
                Ok(()) => Ok(Cow::Borrowed(label)),
                Err(refusal) => Err(format!("`{label}` cannot be a label: {refusal}")),
            },
            Self::Alive {
                variable,
                model,
                soft_delete,
            } => presence(Deleted::Hidden, variable, &soft_delete, model).map(Cow::Owned),
            Self::Deleted {
                variable,
                model,
                soft_delete,
            } => presence(Deleted::Only, variable, &soft_delete, model).map(Cow::Owned),
        }
    }
}

/// The statements `deleted` keeps the instances of `$variable` by, without the last `;`.
fn presence(
    deleted: Deleted,
    variable: &str,
    soft_delete: &SoftDelete,
    model: &'static str,
) -> Result<String, String> {
    let named = !variable.is_empty()
        && variable
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_');
    if !named {
        return Err(format!("`${variable}` cannot be a variable"));
    }
    let statements = deleted
        .statements(variable, soft_delete, model)
        .map_err(|refusal| match refusal {
            TypeqlError::InvalidModel { reason, .. } => reason,
            _ => format!("`{model}` is not declared `soft_delete`: it has no marker to ask for"),
        })?;
    let text = statements.join(" ");
    match text.strip_suffix(';') {
        Some(open) => Ok(open.to_owned()),
        None => Err(format!(
            "`{model}` is not soft-deletable, and none of its players is: nothing hides an \
             instance of it"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTHOR: SoftDelete = SoftDelete {
        own: Some("author-deleted-at"),
        players: &[],
        inherited: None,
    };

    const ESSAYIST: SoftDelete = SoftDelete {
        own: None,
        players: &[],
        inherited: Some(&AUTHOR),
    };

    const REVIEW: SoftDelete = SoftDelete {
        own: None,
        players: &[Some("author-deleted-at"), None],
        inherited: None,
    };

    const fn alive(
        variable: &'static str,
        model: &'static str,
        soft_delete: SoftDelete,
    ) -> QueryPart<'static> {
        QueryPart::Alive {
            variable,
            model,
            soft_delete,
        }
    }

    const fn deleted(
        variable: &'static str,
        model: &'static str,
        soft_delete: SoftDelete,
    ) -> QueryPart<'static> {
        QueryPart::Deleted {
            variable,
            model,
            soft_delete,
        }
    }

    #[test]
    fn an_alive_entity_does_not_own_its_marker_or_the_one_it_inherits() {
        assert_eq!(
            alive("a", "author", AUTHOR).written().as_deref(),
            Ok("not { $a has author-deleted-at $_; }")
        );
        assert_eq!(
            alive("e", "essayist", ESSAYIST).written().as_deref(),
            Ok("not { $e has author-deleted-at $_; }")
        );
    }

    #[test]
    fn an_alive_relation_has_no_deleted_player_either() {
        assert_eq!(
            alive("r", "review", REVIEW).written().as_deref(),
            Ok("not { $r links ($d_r); $d_r has author-deleted-at $_; }")
        );
    }

    #[test]
    fn a_deleted_instance_owns_its_marker() {
        assert_eq!(
            deleted("e", "essayist", ESSAYIST).written().as_deref(),
            Ok("$e has author-deleted-at $_")
        );
    }

    #[test]
    fn a_model_nothing_hides_and_a_variable_that_is_none_are_refused() {
        let nothing = alive("b", "book", SoftDelete::NONE).written();
        assert!(
            nothing
                .expect_err("refused")
                .contains("`book` is not soft-deletable")
        );
        let unmarked = deleted("r", "review", REVIEW).written();
        assert!(unmarked.expect_err("refused").contains("review"));
        let injected = alive("a; delete $a", "author", AUTHOR).written();
        assert!(
            injected
                .expect_err("refused")
                .contains("cannot be a variable")
        );
        assert!(alive("", "author", AUTHOR).written().is_err());
    }
}
