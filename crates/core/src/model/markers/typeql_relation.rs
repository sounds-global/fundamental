//! The [`TypeqlRelation`] extension trait.

use super::{BoundTo, TypeqlDb};
use crate::Model;
use crate::model::typeql::{
    AttributeType, DecodeRefusal, EntityType, OwnedValues, RelationType, RolePlayer, RolePlayers,
    SealedField, SoftDelete, Transition, TypeChanges, Value,
};

/// Extension trait for models stored as TypeDB relations.
///
/// A relation model holds, for each role, the id of every entity that plays it, and beside
/// them the attributes the relation owns. It is identified by its players, unless one of its
/// attributes is its [`KEY`](Self::KEY).
///
/// A subtype's model embeds its supertype's and declares only what it adds: its
/// [`TYPE`](Self::TYPE) names the supertype in `sub`, and its roles and attributes are its own.
/// A role of its own may specialise one it inherits: the relation's players are then in that
/// role and no longer in the inherited one, and the embedded supertype's field for the
/// inherited role is not written and is read back as the same players.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a TypeDB relation",
    label = "missing TypeDB relation implementation",
    note = "Use `#[derive(Relation)]`, with at least one `#[relation(role(Player))]` field, or \
            one `#[relation(sub)]` field that holds its supertype."
)]
pub trait TypeqlRelation: BoundTo<TypeqlDb> + Model + Sized {
    /// How one instance is told from every other: [`ByKey`](crate::model::typeql::ByKey) of
    /// the type of the model's `#[relation(id)]` field, or
    /// [`ByPlayers`](crate::model::typeql::ByPlayers) for a model with none. A subtype's is its
    /// supertype's. It decides which of a repository's operations address one relation.
    type Identity;

    /// The model's roles as a repository's closures name them: a struct with a
    /// [`RoleHandle`](crate::model::typeql::RoleHandle) for each role field, named as the
    /// field. A subtype's holds its supertype's under the name of its `#[relation(sub)]` field,
    /// and dereferences to it, so an inherited role is named as if it were the subtype's own.
    type Roles: Default;

    /// The relation type as TypeQL declares it: what it relates and owns itself, and not what
    /// it inherits.
    const TYPE: RelationType;

    /// The types this one is a subtype of, nearest first, up to the root. Empty for a type with
    /// no supertype.
    const ANCESTORS: &'static [RelationType] = &[];

    /// The attribute type each of this relation's own owned fields is stored under, in field
    /// order; a supertype's fields are listed by the supertype.
    /// One of the relation's own is listed here alone; a shared one is listed by every model
    /// that owns it.
    const ATTRIBUTES: &'static [AttributeType];

    /// The supertypes of each of [`ATTRIBUTES`](Self::ATTRIBUTES), nearest first, in the same
    /// order. A schema that declares this relation declares them too. Shorter than
    /// `ATTRIBUTES` when the last ones have no supertype.
    const ATTRIBUTE_ANCESTORS: &'static [&'static [AttributeType]] = &[];

    /// What the model says was renamed or retired, for the next migration: `was = "…"` on the
    /// struct, a field or a role, and `retired(owns = [...], roles = [...])`.
    const CHANGES: TypeChanges = TypeChanges::NONE;

    /// The labels of the attribute types this relation's own encrypted fields are stored under,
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

    /// How an instance is soft-deleted, and which of its players' deletion hides it: the marker
    /// attribute `#[relation(soft_delete)]` declares, or the one a supertype does, and the
    /// marker of each soft-deletable entity that plays one of its roles. A default read leaves
    /// out a relation that owns its marker, and one any of whose players owns its own.
    const SOFT_DELETE: SoftDelete = SoftDelete::NONE;

    /// The name of the model's field that declares each role, in the order of
    /// [`TYPE`](Self::TYPE)'s roles. An entity names a role it plays by this field.
    const ROLE_FIELDS: &'static [&'static str];

    /// Who plays each role an instance has players in: the entity type, and the `@key`
    /// attribute type one of its instances is matched by.
    ///
    /// First [`TYPE`](Self::TYPE)'s own roles, in their order; then, for a subtype, every role
    /// it inherits and does not specialise, each under the relation type that declares it.
    /// These are the roles [`each_player`](Self::each_player) names.
    const PLAYERS: &'static [RolePlayer];

    /// The supertypes of the entity type that plays each of [`TYPE`](Self::TYPE)'s own roles,
    /// nearest first, in the order of those roles. A role is played by the entity it names and
    /// may be declared by any of these, which that entity inherits it from.
    const PLAYER_ANCESTORS: &'static [&'static [EntityType]] = &[];

    /// The label of the attribute type that identifies one relation, when the model has an id
    /// of its own, or inherits one. `None` for a relation identified by its players alone.
    const KEY: Option<&'static str>;

    /// Calls `visit` with the id of every player of this relation, each under its role's name:
    /// one per required role, none or one per `Option`, one per member of a set. A subtype
    /// hands out its supertype's players, without those of the roles it specialises, then its
    /// own.
    fn each_player(&self, visit: &mut dyn FnMut(&'static str, Value));

    /// Calls `visit` with every attribute value this relation owns, each under its attribute
    /// type's label: one per required field, none or one per `Option`, one per member of a set.
    fn each_owned(&self, visit: &mut dyn FnMut(&'static str, Value));

    /// Calls `visit` with the plaintext of every encrypted field that holds a value, and what
    /// the field is sealed under: the adapter's to encrypt, and left out of
    /// [`each_owned`](Self::each_owned). A relation with an encrypted field has a
    /// [`KEY`](Self::KEY), which its sealed values are bound to.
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

    /// The relation of the players and the attribute values read for one instance.
    ///
    /// Each field takes its players or its values out by its name and leaves the rest, which is
    /// how a subtype hands its supertype what that one holds.
    ///
    /// # Errors
    /// [`DecodeRefusal`] when a required player or value is missing, a single field has
    /// several, or an id or a value is not what its field holds.
    fn from_parts(
        players: &mut RolePlayers,
        owned: &mut OwnedValues,
    ) -> Result<Self, DecodeRefusal>;

    /// The domain this model belongs to (the named connection it is routed to).
    const DOMAIN: &'static str = "default";
}
