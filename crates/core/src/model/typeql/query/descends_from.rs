//! [`descends_from`]: whether a model's type is another, or a subtype of it.

use crate::model::typeql::label_eq::label_eq;

/// Whether the type labelled `label`, whose supertypes are `supertypes`, is the type labelled
/// `of` or a subtype of it.
///
/// `#[derive(Subtypes)]` checks each of its variants with it while the crate compiles, against
/// the variant's [`Queryable::LABEL`](super::Queryable::LABEL) and
/// [`Queryable::SUPERTYPES`](super::Queryable::SUPERTYPES).
///
/// ```
/// use fundamental_core::model::typeql::query::descends_from;
///
/// assert!(descends_from("post", &["content"], "content"));
/// assert!(descends_from("content", &[], "content"));
/// assert!(!descends_from("person", &[], "content"));
/// ```
#[must_use]
pub const fn descends_from(label: &str, supertypes: &[&str], of: &str) -> bool {
    if label_eq(label, of) {
        return true;
    }
    let mut at = 0;
    while at < supertypes.len() {
        if label_eq(supertypes[at], of) {
            return true;
        }
        at += 1;
    }
    false
}
