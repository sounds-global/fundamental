//! What a TypeQL query must not hold to be sent to TypeDB, read from its parsed form.
//!
//! This is support for `fundamental_macros` and `fundamental_typeql`, not an API of its own.
//! `typeql!` and `#[typeql::function]` check a query where it is written, and a transaction
//! checks a query built by hand before it is sent. Both must give the same verdict in the same
//! words, so the walk over the parsed query lives here, once:
//!
//! - [`check_query`] for a query, a schema query included;
//! - [`check_function`] for one function definition.
//!
//! # What is refused
//!
//! A comparison of two literals, such as `1 == 0;`, in a `match` pattern at any depth: in a
//! `not`, a `try`, a branch of an `or`, a subquery of a `fetch`, the body of a function. TypeDB
//! 3.15.0's planner panics on one (`assertion failed: num_input_variables > 0`), which ends a
//! server.
//!
//! Only two bare literals do it. With a variable on a side, a value bound by `given` or a
//! function's argument included, or an expression on a side (`(1) == 1`, `1 + 1 == 2`), the
//! comparison is answered. A write stage refuses a comparison by itself.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod check_function;
mod check_query;
mod walk;

pub use check_function::check_function;
pub use check_query::check_query;
