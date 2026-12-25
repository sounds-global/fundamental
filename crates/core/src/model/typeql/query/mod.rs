//! The typed query vocabulary of a TypeDB model: field handles, the conditions, sort keys and
//! reductions they make, and the traversals between models.
//!
//! `#[derive(Entity)]` and `#[derive(Relation)]` generate a [`FieldHandle`] for their model, with a
//! [`Field`], an [`OptionalField`] or a [`SetField`] for each attribute and a [`Traversal`] for
//! each role. A query hands the handle to a closure, which answers with a [`Predicate`], a
//! [`SortKey`] or a [`Reducer`]. Nothing here names a variable or writes TypeQL: the adapter
//! crate lowers these to one query, with every value bound.

mod aggregated;
mod comparator;
mod descends_from;
mod field;
mod field_handle;
mod group_key;
mod hop;
mod numeric;
mod operand;
mod optional_field;
mod ordered;
mod predicate;
mod queryable;
mod reduced;
mod reducer;
mod reduction_kind;
mod set_field;
mod single_valued;
mod sort_key;
mod subject;
mod supertypes;
mod text;
mod traversal;
mod var;

pub use aggregated::Aggregated;
pub use comparator::Comparator;
pub use descends_from::descends_from;
pub use field::Field;
pub use field_handle::FieldHandle;
pub use group_key::GroupKey;
pub use hop::Hop;
pub use numeric::Numeric;
pub use operand::Operand;
pub use optional_field::OptionalField;
pub use ordered::Ordered;
pub use predicate::Predicate;
pub use queryable::Queryable;
pub use reduced::Reduced;
pub use reducer::Reducer;
pub use reduction_kind::ReductionKind;
pub use set_field::SetField;
pub use sort_key::SortKey;
pub use subject::Subject;
pub use supertypes::supertypes;
pub use text::Text;
pub use traversal::Traversal;
pub use var::Var;
