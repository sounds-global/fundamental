//! The stored-name rules the Fundamental macros and the `fun` CLI both follow.
//!
//! This is support for `fundamental_macros` and `fundamental_cli`, not an API of its own. The
//! macros declare and mount jobs, slices and projections under stored names, and `fun dev`,
//! `fun build` and `fun names check` read an app's sources without building it. Both must agree
//! on:
//!
//! - the [kinds](StoredNameKind), each with its word and its mount macro;
//! - the [`names.lock`](names_lock) file name and line format;
//! - the [marker name](marker_name) of a function;
//! - the [mount list](MountList) grammar;
//! - the [name an attribute gives](GIVEN_NAME_CASES).
//!
//! Each side keeps its own adapter over these: the macros turn a refusal into a compile error
//! with a span, the CLI into an error or an unknown mount.

mod given_name;
mod kind;
mod marker;
mod mount_list;
pub mod names_lock;

pub use given_name::{GIVEN_NAME_CASES, GivenNameCase};
pub use kind::StoredNameKind;
pub use marker::marker_name;
pub use mount_list::MountList;
