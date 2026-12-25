//! The [`TypeqlEntity`] extension trait.

use super::{BoundTo, TypeqlDb};
use crate::Model;
use crate::model::typeql::{
    AttributeType, DecodeRefusal, EntityType, OwnedValues, SealedField, SoftDelete, Transition,
    TypeChanges, Value,
};

/// Extension trait for models stored as TypeDB entities.
///
/// A subtype's model embeds its supertype's and declares only what it adds: its
/// [`TYPE`](Self::TYPE) names the supertype in `sub`, its [`ATTRIBUTES`](Self::ATTRIBUTES) are
/// its own, and its [`ANCESTORS`](Self::ANCESTORS) list every type above it. Its id is its
/// supertype's, and its values are its supertype's and then its own.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a TypeDB entity",
    label = "missing TypeDB entity implementation",
    note = "Use `#[derive(Entity)]`, with one `#[entity(id)]` field, or one `#[entity(sub)]` \
            field that holds its supertype."
)]
pub trait TypeqlEntity: BoundTo<TypeqlDb> + Model + Sized {
    /// The type of this entity's id, stored as its `@key` attribute. A subtype's is its
    /// supertype's.
    type Id;

    /// Returns a reference to this entity's id.
    fn id(&self) -> &Self::Id;

    /// The entity type as TypeQL declares it: what it owns and plays itself, and not what it
    /// inherits.
    const TYPE: EntityType;

    /// The types this one is a subtype of, nearest first: its supertype, that type's supertype,
    /// up to the root. Empty for a type with no supertype.
    ///
    /// What an instance owns and plays is what [`TYPE`](Self::TYPE) and each of these declare:
    /// its key is [`TYPE.key_in(ANCESTORS)`](EntityType::key_in).
    const ANCESTORS: &'static [EntityType] = &[];

    /// The attribute type each of this entity's own fields is stored under, in field order; a
    /// supertype's fields are listed by the supertype. One of
    /// the entity's own is listed here alone; a shared one, declared by a
    /// [`TypeqlAttribute`](super::TypeqlAttribute), is listed by every model that owns it.
    const ATTRIBUTES: &'static [AttributeType];

    /// The supertypes of each of [`ATTRIBUTES`](Self::ATTRIBUTES), nearest first, in the same
    /// order: those a `#[derive(Attribute)]` newtype names with `sub(...)`. A schema that
    /// declares this entity declares them too. Shorter than `ATTRIBUTES` when the last ones
    /// have no supertype.
    const ATTRIBUTE_ANCESTORS: &'static [&'static [AttributeType]] = &[];

    /// What the model says was renamed or retired, for the next migration: `was = "…"` on the
    /// struct or a field, and `retired(owns = [...])`.
    const CHANGES: TypeChanges = TypeChanges::NONE;

    /// The labels of the attribute types this entity's own encrypted fields are stored under,
    /// those being encrypted or decrypted in place among them.
    /// A ciphertext is bound to its attribute's label and to the label of this type, so a
    /// migration renames neither while this is not empty.
    const SEALED: &'static [&'static str] = &[];

    /// Hands `visit` every label the ciphertexts an instance holds are bound to: this type's
    /// label and its [`SEALED`](Self::SEALED) when it has encrypted fields, and, for a subtype,
    /// those of its supertypes first, whose fields its instances hold too.
    fn each_sealed_label(visit: &mut dyn FnMut(&'static str)) {
        if !Self::SEALED.is_empty() {
            visit(Self::TYPE.label);
            for label in Self::SEALED {
                visit(label);
            }
        }
    }

    /// How an instance is soft-deleted: the marker attribute `#[entity(soft_delete)]` declares,
    /// or the one a supertype does. A default read leaves out an instance that owns it; the
    /// marker is among [`TYPE`](Self::TYPE)'s `owns` and [`ATTRIBUTES`](Self::ATTRIBUTES), after
    /// the fields, and is no field of the model.
    const SOFT_DELETE: SoftDelete = SoftDelete::NONE;

    /// Calls `visit` with every attribute value this entity owns, each under its attribute
    /// type's label: one per required field, none or one per `Option`, one per member of a set.
    /// A subtype hands out its supertype's values, then its own.
    fn each_owned(&self, visit: &mut dyn FnMut(&'static str, Value));

    /// Calls `visit` with the plaintext of every encrypted field that holds a value, and what
    /// the field is sealed under. It is the adapter's to encrypt: a plaintext is never a
    /// [`Value`], and [`each_owned`](Self::each_owned) leaves these fields out. A subtype
    /// hands out its supertype's, then its own. A model with no encrypted field hands out none.
    fn each_sealed(&self, visit: &mut dyn FnMut(&SealedField, &[u8])) {
        let _ = visit;
    }

    /// Calls `visit` with every encrypted field an instance holds, and what each is sealed
    /// under today: a subtype hands out its supertype's, under the supertype's label, then its
    /// own. It names the fields [`each_sealed`](Self::each_sealed) hands the plaintext of,
    /// without an instance: what a reseal reads the stored envelopes by. A field in
    /// transition is not among them: see
    /// [`each_field_in_transition`](Self::each_field_in_transition).
    fn each_sealed_field(visit: &mut dyn FnMut(&SealedField)) {
        let _ = visit;
    }

    /// Calls `visit` with every field an instance holds that is being encrypted or decrypted
    /// where it is stored (`sealing`, `unsealing`), what its envelopes are bound to, and which
    /// way it goes: a subtype hands out its supertype's, under the supertype's label, then its
    /// own. It is what the run that converts the stored values reads them by.
    fn each_field_in_transition(visit: &mut dyn FnMut(&SealedField, Transition)) {
        let _ = visit;
    }

    /// The entity of the attribute values read for one instance.
    ///
    /// Each field takes its values out of `owned` by its label and leaves the rest, which is
    /// how a subtype hands its supertype what that one owns.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when a required value is missing, a single field owns several, or a
    /// value is not what its field holds.
    fn from_owned(owned: &mut OwnedValues) -> Result<Self, DecodeRefusal>;

    /// The domain this model belongs to (the named connection it is routed to).
    const DOMAIN: &'static str = "default";
}
