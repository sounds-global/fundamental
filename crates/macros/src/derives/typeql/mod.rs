//! The TypeDB derives: `#[derive(Attribute)]`, `#[derive(Entity)]`, `#[derive(Relation)]` and
//! `#[derive(Subtypes)]`.

pub mod attribute;
mod constraints;
mod declared;
pub mod entity;
mod entity_field;
mod field_shape;
mod handle;
mod label;
mod marker;
mod owner;
mod plays_role;
mod plays_traversal;
pub mod relation;
mod role_field;
mod sealed;
pub mod subtypes;
mod super_field;
