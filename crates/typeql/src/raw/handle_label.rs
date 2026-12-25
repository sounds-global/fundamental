//! [`HandleLabel`]: the label behind one field of a model's query handle.

use fundamental_core::model::typeql::OwnedField;
use fundamental_core::model::typeql::query::{
    Field, FieldHandle, GroupKey, Hop, OptionalField, Predicate, SetField, Traversal,
};

/// What `typeql!` reads the label of `{Type::field}` from: the field of the model's
/// [`FieldHandle`], which is an attribute the model owns or a role it relates or plays.
///
/// ```
/// use fundamental_core::model::typeql::query::{FieldHandle, Queryable, Var};
/// use fundamental_macros::{Entity, Relation};
/// use fundamental_typeql::HandleLabel;
///
/// #[derive(Entity, Debug, PartialEq)]
/// #[entity(plays(Employment::employee))]
/// struct Person {
///     #[entity(id)]
///     id: String,
///     name: String,
/// }
///
/// #[derive(Relation, Debug, PartialEq)]
/// struct Employment {
///     #[relation(role(Person))]
///     employee: String,
/// }
///
/// let person = <Person as Queryable>::Fields::at(Var::slot(0));
/// assert_eq!(HandleLabel::label(&person.name), "person-name");
/// let employment = <Employment as Queryable>::Fields::at(Var::slot(0));
/// assert_eq!(HandleLabel::label(employment.employee()), "employee");
/// ```
///
/// The handle of an encrypted field does not implement it, so `{Type::field}` of one does not
/// compile. The label would be followed by a value, as in `has {Patient::diagnosis} == {text}`
/// or `insert $p has {Patient::diagnosis} {text}`, and TypeDB holds only the ciphertext: the
/// first matches nothing and the second stores the secret in clear. The envelope is selected
/// by the attribute's label, written out.
///
/// ```compile_fail
/// use fundamental_core::secrets::SecretString;
/// use fundamental_macros::Entity;
/// use fundamental_typeql::typeql;
///
/// #[derive(Entity)]
/// struct Patient {
///     #[entity(id)]
///     id: String,
///     diagnosis: SecretString,
/// }
///
/// let _ = typeql! { match $p isa {Patient}, has {Patient::diagnosis} $d; select $d; };
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` is no field that `typeql!` names as `{{Type::field}}`",
    label = "no attribute whose value TypeDB holds, and no role",
    note = "`{{Type::field}}` takes a field of the model that is stored as it is, or a role of \
            a relation",
    note = "an encrypted field is stored as ciphertext, new each time it is written, so a \
            hand-written query can neither compare it to a value nor write it: read and write \
            the model through a repository, or select it whole (`select $p;` into the model), \
            and the field is opened and sealed with the pool's key manager. To select the \
            stored envelope, or to test that the field is set, write the attribute's label \
            out, as in `has patient-diagnosis $d`"
)]
pub trait HandleLabel {
    /// The label of the attribute type, or the name of the role.
    fn label(self) -> &'static str;
}

impl<T: OwnedField> HandleLabel for &Field<T> {
    fn label(self) -> &'static str {
        self.attribute()
    }
}

impl<T: OwnedField> HandleLabel for &OptionalField<T> {
    fn label(self) -> &'static str {
        self.attribute()
    }
}

impl<T: OwnedField> HandleLabel for &SetField<T> {
    fn label(self) -> &'static str {
        // A set handle keeps its attribute to itself; the condition it makes names it.
        match self.is_empty() {
            Predicate::Not(inner) => match *inner {
                Predicate::Owns { attribute, .. } => attribute,
                _ => "",
            },
            _ => "",
        }
    }
}

impl<H: FieldHandle> HandleLabel for Traversal<'_, H> {
    fn label(self) -> &'static str {
        match self.into_var().reached() {
            Some((_, Hop::Relation { role, .. } | Hop::Player { role })) => role,
            None => "",
        }
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::model::typeql::query::Var;

    use super::*;

    #[test]
    fn a_field_of_every_shape_names_its_attribute() {
        let one: Field<String> = Field::new(Var::slot(0), "person-name");
        let optional: OptionalField<i64> = OptionalField::new(Var::slot(0), "person-age");
        let set: SetField<String> = SetField::new(Var::slot(0), "person-tags");
        assert_eq!(HandleLabel::label(&one), "person-name");
        assert_eq!(HandleLabel::label(&optional), "person-age");
        assert_eq!(HandleLabel::label(&set), "person-tags");
    }
}
