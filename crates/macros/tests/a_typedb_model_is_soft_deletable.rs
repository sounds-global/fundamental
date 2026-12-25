//! `#[entity(soft_delete)]` and `#[relation(soft_delete)]` declare the marker a deleted
//! instance owns, and tell a query what to leave out.

use fundamental_core::model::typeql::query::{FieldHandle, Queryable, Var};
use fundamental_core::model::typeql::{Cardinality, OwnedValues, SoftDelete, Value, ValueType};
use fundamental_core::model::{TypeqlEntity, TypeqlRelation};
use fundamental_macros::{Entity, Relation};

#[derive(Entity, Debug, PartialEq)]
#[entity(soft_delete, plays(Authorship::author))]
struct Author {
    #[entity(id)]
    id: String,
    name: Option<String>,
}

/// Soft-deletable as its supertype is.
#[derive(Entity, Debug, PartialEq)]
struct Poet {
    #[entity(sub)]
    author: Author,
    verses: i64,
}

#[derive(Entity, Debug, PartialEq)]
#[entity(
    name = "volume",
    plays(Authorship::book, Sequel::earlier, Sequel::later)
)]
struct Book {
    #[entity(id)]
    id: String,
}

#[derive(Relation, Debug, PartialEq)]
#[relation(soft_delete)]
struct Authorship {
    #[relation(role(Author))]
    author: String,
    #[relation(role(Book))]
    book: String,
    share: i64,
}

/// Not soft-deletable itself, between entities that are not either.
#[derive(Relation, Debug, PartialEq)]
struct Sequel {
    #[relation(role(Book))]
    earlier: String,
    #[relation(role(Book))]
    later: String,
}

#[test]
fn a_soft_deletable_entity_owns_an_optional_marker_after_its_fields() {
    let owns = <Author as TypeqlEntity>::TYPE.owns;
    let labels: Vec<_> = owns.iter().map(|owns| owns.attribute).collect();
    assert_eq!(labels, ["author-id", "author-name", "author-deleted-at"]);
    let marker = owns[2];
    assert_eq!(marker.cardinality, Cardinality::OPTIONAL);
    assert!(!marker.key && !marker.unique);
    assert!(marker.constraints.is_empty());

    let declared = <Author as TypeqlEntity>::ATTRIBUTES[2];
    assert_eq!(declared.label, "author-deleted-at");
    assert_eq!(declared.value, ValueType::DatetimeTz);
    assert_eq!(
        declared.to_string(),
        "attribute author-deleted-at, value datetime-tz;"
    );
}

#[test]
fn a_soft_deletable_relation_owns_its_marker_and_knows_its_players() {
    let owns = <Authorship as TypeqlRelation>::TYPE.owns;
    let labels: Vec<_> = owns.iter().map(|owns| owns.attribute).collect();
    assert_eq!(labels, ["authorship-share", "authorship-deleted-at"]);
    assert_eq!(
        <Authorship as TypeqlRelation>::SOFT_DELETE,
        SoftDelete {
            own: Some("authorship-deleted-at"),
            players: &[Some("author-deleted-at"), None],
            inherited: None,
        }
    );
    assert_eq!(
        <Authorship as TypeqlRelation>::SOFT_DELETE.player_markers(),
        ["author-deleted-at"]
    );
}

#[test]
fn a_model_with_no_marker_says_so_and_declares_nothing_more() {
    assert_eq!(<Book as TypeqlEntity>::SOFT_DELETE, SoftDelete::NONE);
    assert_eq!(<Book as TypeqlEntity>::TYPE.owns.len(), 1);
    let sequel = <Sequel as TypeqlRelation>::SOFT_DELETE;
    assert_eq!(sequel.marker(), None);
    assert_eq!(sequel.player_markers(), Vec::<&str>::new());
    assert!(<Sequel as TypeqlRelation>::TYPE.owns.is_empty());
}

#[test]
fn a_subtype_is_soft_deleted_by_its_supertypes_marker_and_declares_none() {
    let poet = <Poet as TypeqlEntity>::SOFT_DELETE;
    assert_eq!(poet.own, None);
    assert_eq!(poet.marker(), Some("author-deleted-at"));
    let labels: Vec<_> = <Poet as TypeqlEntity>::TYPE
        .owns
        .iter()
        .map(|owns| owns.attribute)
        .collect();
    assert_eq!(labels, ["poet-verses"]);
}

#[test]
fn a_handle_carries_the_marker_of_its_model_and_of_what_it_traverses_to() {
    assert_eq!(
        <Author as Queryable>::SOFT_DELETE.marker(),
        Some("author-deleted-at")
    );
    let author = <Author as Queryable>::Fields::at(Var::slot(0));
    let authorship = author.authorship_author().into_var();
    assert_eq!(
        authorship.soft_delete(),
        Some(<Authorship as TypeqlRelation>::SOFT_DELETE)
    );
    let authorships = <Authorship as Queryable>::Fields::at(authorship);
    let reached = authorships.author().into_var();
    assert_eq!(
        reached.soft_delete(),
        Some(<Author as TypeqlEntity>::SOFT_DELETE)
    );
    let book = authorships.book().into_var();
    assert_eq!(book.soft_delete(), Some(SoftDelete::NONE));
}

#[test]
fn the_marker_is_no_field_so_a_deleted_instance_decodes_as_any_other() {
    // Whatever the marker holds, no field reads it.
    let mut owned = OwnedValues::new(vec![
        ("author-id".to_owned(), Value::String("ada".to_owned())),
        ("author-deleted-at".to_owned(), Value::Integer(0)),
    ]);

    let author = Author::from_owned(&mut owned).expect("decoded");

    assert_eq!(
        author,
        Author {
            id: "ada".to_owned(),
            name: None
        }
    );
    let mut seen = Vec::new();
    author.each_owned(&mut |label, _| seen.push(label));
    assert_eq!(seen, ["author-id"], "and it never writes the marker");
}
