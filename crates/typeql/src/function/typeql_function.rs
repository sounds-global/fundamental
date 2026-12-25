//! [`TypeqlFunction`]: a function the schema defines.

/// A TypeDB function, declared by `#[typeql::function]`: a Rust signature with a TypeQL body.
///
/// The attribute implements it on a type named as the function, so the function is registered
/// by naming it: [`TypeqlSchema::function`](crate::migration::TypeqlSchema::function) for
/// migrations, [`TypeqlDefinition::function`](crate::TypeqlDefinition::function) for a test's
/// schema. The same type is what `{name}` means inside `typeql!`.
///
/// ```
/// use fundamental_macros::Entity;
/// use fundamental_typeql::{Stream, TypeqlFunction, function, typeql};
///
/// #[derive(Entity, Debug, PartialEq)]
/// struct Person {
///     #[entity(id)]
///     id: String,
///     name: String,
/// }
///
/// /// Everyone called `name`.
/// #[function]
/// fn people_named(name: String) -> Stream<Person> {
///     typeql! {
///         match $p isa {Person}, has {Person::name} == $name;
///         return { $p };
///     }
/// }
///
/// assert_eq!(people_named::NAME, "people_named");
/// assert_eq!(
///     people_named::definition(),
///     "fun people_named($name: string) -> { person }:\n\
///      match $p isa person, has person-name == $name;\n\
///      return { $p };"
/// );
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a TypeDB function",
    label = "not declared with `#[typeql::function]`",
    note = "a function is a `fn` with `#[typeql::function]` and a `typeql!` body; it is \
            registered and called by its own name"
)]
pub trait TypeqlFunction {
    /// The function's name in the schema.
    const NAME: &'static str;

    /// The function as a schema defines it: `fun name($argument: type, …) -> …: …`, without
    /// the `define` before it.
    fn definition() -> String;
}
