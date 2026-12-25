//! [`QueryPart`]: one piece of a query's text, as `typeql!` hands it over.

/// One piece of the text of a [`TypedQuery`](crate::TypedQuery).
///
/// `typeql!` splits a query at every `{Type}` and `{Type::field}`: what was written is
/// [`Text`](Self::Text), and what a model declares is a [`Label`](Self::Label), checked before
/// it becomes text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryPart<'a> {
    /// TypeQL as it was written, checked by the grammar when the macro expanded.
    Text(&'a str),
    /// The label of a type, a role or a function, as a model declares it.
    Label(&'a str),
}
