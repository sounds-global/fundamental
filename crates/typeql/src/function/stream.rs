//! [`Stream`]: the return type of a function that answers many.

use std::marker::PhantomData;

/// What a `#[typeql::function]` returns when it answers every match and not one: `Stream<T>`
/// is TypeQL's `-> { T }`, and its body ends in `return { $x };`.
///
/// It is only ever written in such a signature, where the attribute reads it: the function
/// that is generated answers a `Vec<T>`. No value of it exists.
///
/// ```
/// use fundamental_typeql::{Stream, TypeqlFunction, function, typeql};
///
/// #[function]
/// fn ages_over(least: i64) -> Stream<i64> {
///     typeql! {
///         match $p isa person, has age $a; $a >= $least; let $v = $a + 0;
///         return { $v };
///     }
/// }
///
/// assert!(ages_over::definition().starts_with("fun ages_over($least: integer) -> { integer }:"));
/// ```
#[derive(Debug)]
pub struct Stream<T> {
    /// `fn() -> T`: nothing is held, and nothing outside this module can make one.
    answers: PhantomData<fn() -> T>,
}
