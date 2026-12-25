//! [`AttributeModel`]: one attribute type of a [`SchemaModel`](super::SchemaModel).

use fundamental_core::model::typeql::{AttributeType, ValueType};

use super::constraints::Constraints;

/// An attribute type, owned and comparable, without its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AttributeModel {
    /// The label of its supertype, if any.
    pub(crate) sub: Option<String>,
    /// Whether it is `@abstract`.
    pub(crate) is_abstract: bool,
    /// Whether it is `@independent`.
    pub(crate) independent: bool,
    /// The value type it declares itself; `None` for a subtype that takes its supertype's.
    pub(crate) value: Option<ValueType>,
    /// The constraints on its values.
    pub(crate) constraints: Constraints,
}

impl AttributeModel {
    /// An attribute type that declares nothing yet.
    pub(crate) fn bare() -> Self {
        Self {
            sub: None,
            is_abstract: false,
            independent: false,
            value: None,
            constraints: Constraints::default(),
        }
    }

    /// The attribute type a model declares; refused by what is wrong with its constraints,
    /// as [`Constraints::of`] says it.
    pub(crate) fn of(declared: &AttributeType) -> Result<Self, String> {
        let constraints = Constraints::of(declared.constraints)?;
        let says_value = declared.sub.is_none() || !constraints.is_empty();
        Ok(Self {
            sub: declared.sub.map(str::to_owned),
            is_abstract: declared.is_abstract,
            independent: declared.independent,
            value: says_value.then_some(declared.value),
            constraints,
        })
    }

    /// The statement declaring it under `label`, without the `define` keyword.
    pub(crate) fn written(&self, label: &str) -> String {
        let mut text = format!("attribute {label}");
        if self.is_abstract {
            text.push_str(" @abstract");
        }
        if self.independent {
            text.push_str(" @independent");
        }
        if let Some(parent) = &self.sub {
            text.push_str(", sub ");
            text.push_str(parent);
        }
        if let Some(value) = self.value {
            text.push_str(", value ");
            text.push_str(value.as_typeql());
            text.push_str(&self.constraints.written());
        }
        text.push(';');
        text
    }
}
