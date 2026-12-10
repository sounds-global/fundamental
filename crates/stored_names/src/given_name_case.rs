//! One attribute as written on a function, and the stored name it gives.

use syn::Attribute;
use syn::parse::Parser as _;

use super::StoredNameKind;

/// One attribute as written on a function, and the stored name it gives, when it gives one.
#[derive(Debug, Clone, Copy)]
pub struct GivenNameCase {
    /// The kind of declaration the attribute is.
    pub kind: StoredNameKind,
    /// The attribute, as written: `#[slice(Animal, "mine")]`.
    pub attribute: &'static str,
    /// The name it gives; none when the function's own is used.
    pub given: Option<&'static str>,
}

impl GivenNameCase {
    /// The attribute parsed; none when [`attribute`](Self::attribute) is not exactly one outer
    /// attribute.
    #[must_use]
    pub fn parsed(&self) -> Option<Attribute> {
        let mut attributes = Attribute::parse_outer.parse_str(self.attribute).ok()?;
        match (attributes.pop(), attributes.is_empty()) {
            (Some(attribute), true) => Some(attribute),
            _ => None,
        }
    }
}
