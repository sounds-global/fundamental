//! TypeDB-specific model metadata: a model's types as TypeQL declares them.

mod attribute_type;
mod attribute_value;
mod cardinality;
mod check_label;
mod entity_type;
mod label_refusal;
mod owned_field;
mod owns;
mod plays;
mod relation_type;
mod role;
mod string_literal;
mod value_constraint;
mod value_type;

pub use attribute_type::AttributeType;
pub use attribute_value::AttributeValue;
pub use cardinality::Cardinality;
pub use check_label::check_label;
pub use entity_type::EntityType;
pub use label_refusal::LabelRefusal;
pub use owned_field::OwnedField;
pub use owns::Owns;
pub use plays::Plays;
pub use relation_type::RelationType;
pub use role::Role;
pub use string_literal::StringLiteral;
pub use value_constraint::ValueConstraint;
pub use value_type::ValueType;
