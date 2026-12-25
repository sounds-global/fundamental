//! An attribute subtype holds what its supertype does, and an abstract one has an abstract
//! supertype. A concrete subtype of the concrete `Email` is no error.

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

#[derive(Attribute)]
#[attribute(abstract, sub(Email))]
struct AnyEmail(String);

fn main() {}
