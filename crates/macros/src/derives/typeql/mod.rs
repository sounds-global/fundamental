//! The TypeDB derives: `#[derive(Attribute)]`, `#[derive(Entity)]` and `#[derive(Relation)]`.

pub mod attribute;
mod constraints;
pub mod entity;
mod entity_field;
mod field_shape;
mod label;
mod owner;
mod plays_role;
pub mod relation;
mod role_field;
