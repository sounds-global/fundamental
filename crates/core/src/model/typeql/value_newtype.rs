//! [`ValueNewtype`]: a field type that behaves in a query as the value it wraps.

/// A model field's type that wraps one value and is stored as it: a `#[derive(Attribute)]`
/// newtype, or a typed id from `#[derive(Identifier)]`. Both derives implement it.
///
/// In a typed query it behaves as its [`Inner`](Self::Inner) value does: it is
/// [`Ordered`](super::query::Ordered), [`Text`](super::query::Text) and
/// [`Numeric`](super::query::Numeric) exactly when that type is, so a newtype over a `String`
/// is compared, sorted and searched as a `String`, and one over a `bool` has no order.
///
/// A typed id whose [`Identifier`](crate::model::Identifier) is written by hand implements
/// this beside it, in one line.
///
/// ```
/// use fundamental_core::model::Identifier;
/// use fundamental_core::model::typeql::query::{Field, Var};
/// use fundamental_core::model::typeql::{OwnedField, Value, ValueNewtype};
///
/// #[derive(Clone)]
/// struct PersonId(String);
///
/// impl Identifier for PersonId {
///     type Inner = String;
///     fn from_inner(inner: String) -> Self { Self(inner) }
///     fn as_inner(&self) -> &String { &self.0 }
///     fn into_inner(self) -> String { self.0 }
/// }
///
/// impl ValueNewtype for PersonId {
///     type Inner = String;
/// }
///
/// // Stored as the text it wraps, because it is an `Identifier` over an attribute value.
/// assert_eq!(PersonId("ada".into()).to_value(), Value::String("ada".into()));
///
/// // Ordered and text, because a `String` is.
/// let id: Field<PersonId> = Field::new(Var::slot(0), "person-id");
/// let _ = id.gt(PersonId("m".into()));
/// let _ = id.starts_with("a");
/// let _ = id.asc();
/// ```
#[diagnostic::on_unimplemented(
    message = "a field that holds `{Self}` cannot be used this way in a query",
    label = "`{Self}` has no order, is not text or is not a number",
    note = "`gt`, `gte`, `lt`, `lte`, `asc`, `desc`, `min` and `max` take a field whose value \
            has an order: a number, a string, an id or a date, not a `bool`.",
    note = "`contains`, `starts_with` and `like` take a field that holds a `String`; `sum`, \
            `mean`, `median` and `std` one that holds an integer or an `f64`.",
    note = "A `#[derive(Attribute)]` newtype and a `#[derive(Identifier)]` id have each of \
            these exactly when the value they wrap has. `eq`, `ne` and `one_of` compare any \
            field."
)]
pub trait ValueNewtype {
    /// The type of the value it wraps and is stored as.
    type Inner;
}
