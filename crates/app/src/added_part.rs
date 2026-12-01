//! [`AddedPart`] — a part added to an app, with the name of its type.

use crate::AppPart;

/// A part added with [`App::part`](crate::App::part), kept with its type's name so a log or an
/// error can say which part did what.
pub(crate) struct AddedPart<S> {
    /// The part's type, as [`type_name`](std::any::type_name) gives it.
    pub(crate) name: &'static str,
    /// The part itself.
    pub(crate) part: Box<dyn AppPart<S>>,
}
