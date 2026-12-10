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
//! - the name an attribute gives, as a table of cases both sides' tests read.
//!
//! Each side keeps its own adapter over these: the macros turn a refusal into a compile error
//! with a span, the CLI into an error or an unknown mount.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod given_name_case;
mod given_name_cases;
mod marker_name;
mod mount_list;
pub mod names_lock;
mod stored_name_kind;

#[doc(hidden)]
pub use given_name_case::GivenNameCase;
#[doc(hidden)]
pub use given_name_cases::GIVEN_NAME_CASES;
pub use marker_name::marker_name;
pub use mount_list::MountList;
pub use stored_name_kind::StoredNameKind;
