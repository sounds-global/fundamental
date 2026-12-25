//! An attribute subtype holds what its supertype does, and its supertype is abstract.

use fundamental_macros::Attribute;

#[derive(Attribute)]
#[attribute(abstract)]
struct Id(String);

#[derive(Attribute)]
#[attribute(sub(Id))]
struct PageNumber(i64);

#[derive(Attribute)]
struct Email(String);

#[derive(Attribute)]
#[attribute(sub(Email))]
struct WorkEmail(String);

fn main() {}
