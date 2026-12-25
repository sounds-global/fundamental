//! A function's `return` is held to its Rust return type, and its body binds no value.

use fundamental::typeql;
use fundamental::typeql::Stream;

#[typeql::function]
fn first_name() -> Stream<String> {
    typeql! { match $p isa person, has name $n; return first $n; }
}

#[typeql::function]
fn names() -> Option<String> {
    typeql! { match $p isa person, has name $n; return { $n }; }
}

#[typeql::function]
fn name_and_age() -> (String, i64) {
    typeql! { match $p isa person, has name $n; return first $n; }
}

#[typeql::function]
fn named(wanted: String) -> Stream<String> {
    typeql! { match $p isa person, has name $n; $n == {wanted}; return { $n }; }
}

fn main() {}
