//! [`supertypes`]: the labels of every type above a subtype.

/// The labels of the supertypes of a type whose direct supertype is labelled `parent`, nearest
/// first: `parent`, then `above`, which are `parent`'s own.
///
/// A derive writes a subtype's [`Queryable::SUPERTYPES`](super::Queryable::SUPERTYPES) with it.
///
/// ```
/// use fundamental_core::model::typeql::query::supertypes;
///
/// const ABOVE: [&str; 2] = supertypes("post", &["content"]);
/// assert_eq!(ABOVE, ["post", "content"]);
/// ```
///
/// # Panics
/// When `N` is not one more than the length of `above`. A derive writes both, so this is a
/// compile error and never a running program's.
#[must_use]
pub const fn supertypes<const N: usize>(
    parent: &'static str,
    above: &[&'static str],
) -> [&'static str; N] {
    assert!(
        N == above.len() + 1,
        "the supertypes are the parent and each of its own"
    );
    let mut labels = [parent; N];
    let mut at = 0;
    while at < above.len() {
        labels[at + 1] = above[at];
        at += 1;
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_with_a_root_supertype_has_that_one_above_it() {
        const ABOVE: [&str; 1] = supertypes("content", &[]);
        assert_eq!(ABOVE, ["content"]);
    }

    #[test]
    #[should_panic(expected = "the supertypes are the parent and each of its own")]
    fn a_list_of_another_length_is_refused() {
        let _: [&str; 3] = supertypes("post", &["content"]);
    }
}
