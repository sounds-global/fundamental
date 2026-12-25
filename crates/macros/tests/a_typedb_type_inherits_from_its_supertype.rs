//! A subtype's model embeds its supertype's: `#[entity(sub)]`, `#[relation(sub)]` with roles
//! that specialise, `#[attribute(sub(...))]`, and `#[derive(Subtypes)]` for a read that returns
//! any of them.

use std::collections::BTreeSet;

use fundamental_core::model::typeql::{
    DecodeRefusal, OwnedField, OwnedValues, Plays, RolePlayer, RolePlayers, Value, ValueType,
};
use fundamental_core::model::{TypeqlAttribute, TypeqlEntity, TypeqlRelation, TypeqlSubtypes};
use fundamental_macros::{Attribute, Entity, Relation, Subtypes};

#[derive(Attribute)]
#[attribute(abstract)]
struct Id(String);

#[derive(Attribute, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[attribute(sub(Id))]
struct ContentId(String);

#[derive(Attribute, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[attribute(sub(Id), name = "person-key", regex = "^p-")]
struct PersonId(String);

#[derive(Entity, Debug, PartialEq)]
#[entity(abstract, plays(Viewing::viewed))]
struct Content {
    #[entity(id)]
    id: ContentId,
    title: String,
}

#[derive(Entity, Debug, PartialEq)]
struct Post {
    #[entity(sub)]
    content: Content,
    body: String,
    tags: BTreeSet<String>,
}

#[derive(Entity, Debug, PartialEq)]
#[entity(plays(Pinning::pinned))]
struct PinnedPost {
    #[entity(sub)]
    post: Post,
    rank: Option<i64>,
}

#[derive(Entity, Debug, PartialEq)]
struct Page {
    #[entity(sub)]
    content: Content,
    slug: String,
}

#[derive(Subtypes, Debug, PartialEq)]
#[subtypes(of = Content)]
enum AnyContent {
    Post(Post),
    Pinned(PinnedPost),
    Page(Page),
}

/// A supertype that is not abstract is one of its own variants.
#[derive(Subtypes, Debug, PartialEq)]
#[subtypes(of = Post)]
enum AnyPost {
    Plain(Post),
    Pinned(PinnedPost),
}

#[derive(Entity)]
#[entity(plays(Viewing::viewer, Rewatching::rewatcher, Pinning::editor))]
struct Person {
    #[entity(id)]
    id: PersonId,
}

#[derive(Relation, Debug, PartialEq)]
#[relation(abstract)]
struct Interaction {
    #[relation(role(Person), abstract)]
    subject: Option<PersonId>,
    at: i64,
}

#[derive(Relation, Debug, PartialEq)]
struct Viewing {
    #[relation(sub)]
    interaction: Interaction,
    #[relation(role(Person), specialises = Interaction::subject)]
    viewer: PersonId,
    // `Content` declares the role, and a `Post` inherits it.
    #[relation(role(Post))]
    viewed: ContentId,
    seconds: Option<i64>,
}

#[derive(Relation, Debug, PartialEq)]
struct Rewatching {
    #[relation(sub)]
    viewing: Viewing,
    #[relation(role(Person), specialises = Viewing::viewer)]
    rewatcher: PersonId,
    times: i64,
}

#[derive(Relation, Debug, PartialEq)]
struct Pinning {
    #[relation(role(PinnedPost))]
    pinned: ContentId,
    #[relation(role(Person))]
    editor: PersonId,
}

fn content_id(id: &str) -> ContentId {
    ContentId(id.to_owned())
}

fn person_id(id: &str) -> PersonId {
    PersonId(id.to_owned())
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

/// A pinned post, three types deep, with a field of every level filled in.
fn pinned() -> PinnedPost {
    PinnedPost {
        post: Post {
            content: Content {
                id: content_id("c1"),
                title: "Notes".to_owned(),
            },
            body: "On engines.".to_owned(),
            tags: BTreeSet::from(["maths".to_owned()]),
        },
        rank: Some(1),
    }
}

/// What `entity` owns, as TypeDB would return it.
fn owned_by<E: TypeqlEntity>(entity: &E) -> Vec<(String, Value)> {
    let mut owned = Vec::new();
    entity.each_owned(&mut |label, value| owned.push((label.to_owned(), value)));
    owned
}

/// The players of `relation`, as TypeDB would return them.
fn players_of<R: TypeqlRelation>(relation: &R) -> Vec<(String, Value)> {
    let mut players = Vec::new();
    relation.each_player(&mut |role, id| players.push((role.to_owned(), id)));
    players
}

/// What `relation` owns, as TypeDB would return it.
fn owned_by_relation<R: TypeqlRelation>(relation: &R) -> Vec<(String, Value)> {
    let mut owned = Vec::new();
    relation.each_owned(&mut |label, value| owned.push((label.to_owned(), value)));
    owned
}

/// `relation` read back from what it hands out.
fn read_back<R: TypeqlRelation>(relation: &R) -> Result<R, DecodeRefusal> {
    R::from_parts(
        &mut RolePlayers::new(players_of(relation)),
        &mut OwnedValues::new(owned_by_relation(relation)),
    )
}

fn rewatching() -> Rewatching {
    Rewatching {
        viewing: Viewing {
            interaction: Interaction {
                subject: Some(person_id("p-ada")),
                at: 1843,
            },
            viewer: person_id("p-ada"),
            viewed: content_id("c1"),
            seconds: None,
        },
        rewatcher: person_id("p-ada"),
        times: 3,
    }
}

#[test]
fn an_abstract_attribute_and_its_subtype_are_written_as_their_define_statements() {
    assert_eq!(
        Id::TYPE.to_string(),
        "attribute id @abstract, value string;"
    );
    assert_eq!(ContentId::TYPE.to_string(), "attribute content-id, sub id;");
    assert_eq!(
        PersonId::TYPE.to_string(),
        r#"attribute person-key, sub id, value string @regex("^p-");"#
    );
}

#[test]
fn an_attribute_subtype_holds_what_its_supertype_does_and_lists_it_above() {
    assert_eq!(ContentId::TYPE.sub, Some("id"));
    assert_eq!(ContentId::TYPE.value, ValueType::String);
    assert_eq!(ContentId::ANCESTORS, [Id::TYPE]);
    assert!(Id::ANCESTORS.is_empty());
    assert_eq!(<ContentId as OwnedField>::SHARED, Some(ContentId::TYPE));
}

#[test]
fn an_abstract_entity_says_so_and_declares_what_it_owns_and_plays() {
    assert_eq!(
        Content::TYPE.to_string(),
        "entity content @abstract, owns content-id @key, owns content-title @card(1..1), \
         plays viewing:viewed;"
    );
}

#[test]
fn a_subtype_names_its_supertype_and_declares_only_what_it_adds() {
    assert_eq!(
        Post::TYPE.to_string(),
        "entity post, sub content, owns post-body @card(1..1), owns post-tags @card(0..);"
    );
    assert_eq!(
        PinnedPost::TYPE.to_string(),
        "entity pinned-post, sub post, owns pinned-post-rank @card(0..1), \
         plays pinning:pinned;"
    );
    assert_eq!(
        Page::TYPE.to_string(),
        "entity page, sub content, owns page-slug @card(1..1);"
    );
}

#[test]
fn a_subtype_lists_only_the_attribute_types_of_its_own_fields() {
    let labels: Vec<&str> = Post::ATTRIBUTES.iter().map(|ty| ty.label).collect();
    assert_eq!(labels, ["post-body", "post-tags"]);
    assert_eq!(Content::ATTRIBUTES[0], ContentId::TYPE);
}

#[test]
fn a_type_lists_every_type_above_it_nearest_first() {
    assert!(Content::ANCESTORS.is_empty());
    assert_eq!(Post::ANCESTORS, [Content::TYPE]);
    assert_eq!(PinnedPost::ANCESTORS, [Post::TYPE, Content::TYPE]);
}

#[test]
fn a_subtype_is_keyed_by_the_key_it_inherits() {
    assert_eq!(PinnedPost::TYPE.key(), None);
    assert_eq!(
        PinnedPost::TYPE.key_in(PinnedPost::ANCESTORS),
        Some("content-id")
    );
}

#[test]
fn a_subtype_is_identified_by_its_supertypes_id_however_deep() {
    let pinned = pinned();
    assert_eq!(pinned.id(), &content_id("c1"));
    assert_eq!(pinned.post.id(), &content_id("c1"));
    assert_eq!(pinned.post.content.id(), &content_id("c1"));
}

#[test]
fn a_subtype_hands_out_its_supertypes_values_then_its_own() {
    assert_eq!(
        owned_by(&pinned()),
        [
            ("content-id".to_owned(), text("c1")),
            ("content-title".to_owned(), text("Notes")),
            ("post-body".to_owned(), text("On engines.")),
            ("post-tags".to_owned(), text("maths")),
            ("pinned-post-rank".to_owned(), Value::Integer(1)),
        ]
    );
}

#[test]
fn a_subtype_is_read_back_through_every_level_from_what_it_owns() {
    let mut owned = owned_by(&pinned());
    owned.reverse();
    let read = PinnedPost::from_owned(&mut OwnedValues::new(owned));
    assert_eq!(read, Ok(pinned()));
}

#[test]
fn a_subtype_missing_a_value_it_inherits_is_refused() {
    let mut owned = owned_by(&pinned());
    owned.retain(|(label, _)| label != "content-title");
    assert_eq!(
        PinnedPost::from_owned(&mut OwnedValues::new(owned)),
        Err(DecodeRefusal::Missing {
            attribute: "content-title"
        })
    );
}

/// No players: what is read beside an entity.
fn nobody() -> RolePlayers {
    RolePlayers::new(Vec::new())
}

/// `entity` read as a variant of `S`, as an instance whose exact type is labelled `label`.
fn read_as<S: TypeqlSubtypes, E: TypeqlEntity>(
    label: &str,
    entity: &E,
) -> Result<S, DecodeRefusal> {
    S::from_parts(label, nobody(), OwnedValues::new(owned_by(entity)))
}

#[test]
fn a_choice_of_subtypes_lists_the_exact_type_of_each_variant() {
    assert_eq!(AnyContent::VARIANTS, ["post", "pinned-post", "page"]);
    assert_eq!(AnyContent::VARIANTS[1], PinnedPost::TYPE.label);
    assert_eq!(<AnyContent as TypeqlSubtypes>::Of::TYPE.label, "content");
    assert!(AnyContent::PLAYERS.iter().all(|players| players.is_empty()));
}

#[test]
fn an_instance_is_read_as_the_variant_of_its_exact_type() {
    let pinned_post = pinned();
    let read = read_as("pinned-post", &pinned_post);
    assert_eq!(read, Ok(AnyContent::Pinned(pinned())));

    let read = read_as("post", &pinned_post.post);
    assert_eq!(read, Ok(AnyContent::Post(pinned().post)));

    let page = Page {
        content: Content {
            id: content_id("c2"),
            title: "About".to_owned(),
        },
        slug: "about".to_owned(),
    };
    let read = read_as("page", &page);
    assert_eq!(read, Ok(AnyContent::Page(page)));
}

#[test]
fn a_concrete_supertype_is_a_variant_of_its_own_choice() {
    let post = pinned().post;
    let read = read_as("post", &post);
    assert_eq!(read, Ok(AnyPost::Plain(post)));
    let read = read_as("pinned-post", &pinned());
    assert_eq!(read, Ok(AnyPost::Pinned(pinned())));
}

#[test]
fn an_instance_of_a_type_no_variant_lists_is_refused_by_its_label() {
    let refused: Result<AnyContent, _> = read_as("video", &pinned());
    assert_eq!(
        refused,
        Err(DecodeRefusal::UnlistedType {
            of: "content",
            found: "video".to_owned()
        })
    );
    // The supertype itself is abstract and no variant: an instance is never exactly a `content`.
    let refused: Result<AnyContent, _> = read_as("content", &pinned());
    assert_eq!(
        refused.map_err(|refusal| refusal.to_string()),
        Err(
            "an instance of `content` was read as a `content`, and no variant lists that type: \
             add one for it"
                .to_owned()
        )
    );
}

#[test]
fn a_variant_whose_values_are_not_its_model_is_refused_as_the_model_is() {
    let refused: Result<AnyContent, _> = read_as("page", &pinned().post.content);
    assert_eq!(
        refused,
        Err(DecodeRefusal::Missing {
            attribute: "page-slug"
        })
    );
}

/// The relations under a viewing, which is one of its own variants.
#[derive(Subtypes, Debug, PartialEq)]
#[subtypes(of = Viewing)]
enum AnyViewing {
    Once(Viewing),
    Again(Rewatching),
}

#[test]
fn a_choice_of_relation_subtypes_reads_each_with_the_players_of_its_exact_type() {
    assert_eq!(AnyViewing::VARIANTS, ["viewing", "rewatching"]);
    assert_eq!(AnyViewing::PLAYERS[0], Viewing::PLAYERS);
    assert_eq!(AnyViewing::PLAYERS[1], Rewatching::PLAYERS);

    let again = rewatching();
    let read = AnyViewing::from_parts(
        "rewatching",
        RolePlayers::new(players_of(&again)),
        OwnedValues::new(owned_by_relation(&again)),
    );
    assert_eq!(read, Ok(AnyViewing::Again(rewatching())));

    let once = rewatching().viewing;
    let read = AnyViewing::from_parts(
        "viewing",
        RolePlayers::new(players_of(&once)),
        OwnedValues::new(owned_by_relation(&once)),
    );
    assert_eq!(read, Ok(AnyViewing::Once(once)));
}

#[test]
fn a_subtypes_handle_reaches_what_it_inherits_as_its_own_and_through_its_supertype() {
    use fundamental_core::model::typeql::query::{
        FieldHandle as _, Predicate, Queryable, Subject, Var,
    };

    let attribute = |predicate: Predicate| match predicate {
        Predicate::Compare {
            subject: Subject::Attribute { attribute, .. },
            ..
        } => attribute,
        other => panic!("not a comparison of an attribute: {other:?}"),
    };
    let pinned = <PinnedPost as Queryable>::Fields::at(Var::slot(0));
    assert_eq!(attribute(pinned.rank.eq(1)), "pinned-post-rank");
    assert_eq!(attribute(pinned.body.eq("x")), "post-body");
    assert_eq!(attribute(pinned.title.eq("x")), "content-title");
    assert_eq!(
        attribute(pinned.post.content.title.eq("x")),
        "content-title"
    );
    assert_eq!(attribute(pinned.id.eq(content_id("c1"))), "content-id");
    // A traversal of a role a supertype plays.
    let _ = pinned.viewing_viewed().exists();

    let again = <Rewatching as Queryable>::Fields::at(Var::slot(0));
    assert_eq!(attribute(again.times.gt(1)), "rewatching-times");
    assert_eq!(attribute(again.at.gt(1)), "interaction-at");
    let _ = again.viewed().exists();

    assert_eq!(<PinnedPost as Queryable>::SUPERTYPES, ["post", "content"]);
    assert_eq!(
        [
            <Content as Queryable>::IS_ABSTRACT,
            <Post as Queryable>::IS_ABSTRACT
        ],
        [true, false]
    );
    assert_eq!(
        <Rewatching as Queryable>::SUPERTYPES,
        ["viewing", "interaction"]
    );
}

#[test]
fn an_abstract_relation_and_its_abstract_role_say_so() {
    assert_eq!(
        Interaction::TYPE.to_string(),
        "relation interaction @abstract, relates subject @abstract @card(0..1), \
         owns interaction-at @card(1..1);"
    );
}

#[test]
fn a_relation_subtype_names_its_supertype_and_the_role_it_specialises() {
    assert_eq!(
        Viewing::TYPE.to_string(),
        "relation viewing, sub interaction, relates viewer as subject @card(1..1), \
         relates viewed @card(1..1), owns viewing-seconds @card(0..1);"
    );
    assert_eq!(
        Rewatching::TYPE.to_string(),
        "relation rewatching, sub viewing, relates rewatcher as viewer @card(1..1), \
         owns rewatching-times @card(1..1);"
    );
    assert_eq!(Rewatching::ANCESTORS, [Viewing::TYPE, Interaction::TYPE]);
    assert_eq!(Rewatching::ROLE_FIELDS, ["rewatcher"]);
}

#[test]
fn a_relation_subtype_has_the_players_of_its_roles_and_of_those_it_still_inherits() {
    let roles = |players: &[RolePlayer]| players.iter().map(|player| player.role).collect();
    let viewing: Vec<&str> = roles(Viewing::PLAYERS);
    assert_eq!(viewing, ["viewer", "viewed"], "`subject` is specialised");
    let rewatching: Vec<&str> = roles(Rewatching::PLAYERS);
    assert_eq!(
        rewatching,
        ["rewatcher", "viewed"],
        "`viewer` is specialised"
    );
}

#[test]
fn a_role_played_by_a_subtype_finds_its_player_by_the_key_it_inherits() {
    assert_eq!(
        Viewing::PLAYERS[1],
        RolePlayer {
            role: "viewed",
            relation: "viewing",
            is_abstract: false,
            entity: "post",
            key: "content-id",
        }
    );
    assert_eq!(
        Rewatching::PLAYERS[1].relation,
        "viewing",
        "an inherited role is labelled by the relation that declares it"
    );
    assert_eq!(Rewatching::PLAYERS[0].relation, "rewatching");
    assert!(Interaction::PLAYERS[0].is_abstract);
    assert!(!Viewing::PLAYERS[0].is_abstract);
    assert_eq!(Viewing::PLAYER_ANCESTORS[1], [Content::TYPE]);
    assert_eq!(Pinning::PLAYERS[0].entity, "pinned-post");
    assert_eq!(Pinning::PLAYERS[0].key, "content-id");
    assert_eq!(Pinning::PLAYER_ANCESTORS[0], [Post::TYPE, Content::TYPE]);
}

#[test]
fn an_entity_plays_a_specialising_role_and_nobody_declares_the_abstract_one() {
    assert_eq!(
        Person::TYPE.plays,
        [
            Plays {
                relation: "viewing",
                role: "viewer",
            },
            Plays {
                relation: "rewatching",
                role: "rewatcher",
            },
            Plays {
                relation: "pinning",
                role: "editor",
            },
        ]
    );
}

#[test]
fn a_relation_subtype_hands_out_the_specialising_roles_players_and_not_the_supertypes() {
    assert_eq!(
        players_of(&rewatching()),
        [
            ("viewed".to_owned(), text("c1")),
            ("rewatcher".to_owned(), text("p-ada")),
        ],
        "`subject` and `viewer` are specialised: TypeDB takes no player in them"
    );
    assert_eq!(
        owned_by_relation(&rewatching()),
        [
            ("interaction-at".to_owned(), Value::Integer(1843)),
            ("rewatching-times".to_owned(), Value::Integer(3)),
        ]
    );
}

#[test]
fn a_relation_subtype_is_read_back_with_its_supertypes_roles_filled_from_its_own() {
    assert_eq!(read_back(&rewatching()), Ok(rewatching()));
    let viewing = rewatching().viewing;
    assert_eq!(read_back(&viewing), Ok(rewatching().viewing));
}

#[test]
fn the_specialising_field_is_the_one_stored_when_the_supertypes_disagrees() {
    let mut stale = rewatching();
    stale.viewing.viewer = person_id("p-grace");
    stale.viewing.interaction.subject = None;
    assert_eq!(read_back(&stale), Ok(rewatching()));
}

#[test]
fn a_relation_subtype_missing_the_specialising_roles_player_is_refused() {
    let mut players = players_of(&rewatching());
    players.retain(|(role, _)| role != "rewatcher");
    let mut owned = OwnedValues::new(owned_by_relation(&rewatching()));
    assert_eq!(
        Rewatching::from_parts(&mut RolePlayers::new(players), &mut owned),
        Err(DecodeRefusal::NoPlayer { role: "viewer" }),
        "the embedded supertype is built first, of the players its role is given"
    );
}

#[test]
fn every_type_of_the_hierarchies_is_one_valid_define() {
    let attribute_types = [Id::TYPE, ContentId::TYPE, PersonId::TYPE];
    let owned: BTreeSet<String> = Content::ATTRIBUTES
        .iter()
        .chain(Post::ATTRIBUTES)
        .chain(PinnedPost::ATTRIBUTES)
        .chain(Page::ATTRIBUTES)
        .chain(Person::ATTRIBUTES)
        .chain(Interaction::ATTRIBUTES)
        .chain(Viewing::ATTRIBUTES)
        .chain(Rewatching::ATTRIBUTES)
        .chain(Pinning::ATTRIBUTES)
        .filter(|ty| !attribute_types.contains(ty))
        .map(ToString::to_string)
        .collect();
    let statements: Vec<String> = attribute_types
        .iter()
        .map(ToString::to_string)
        .chain(owned)
        .chain([
            Content::TYPE.to_string(),
            Post::TYPE.to_string(),
            PinnedPost::TYPE.to_string(),
            Page::TYPE.to_string(),
            Person::TYPE.to_string(),
            Interaction::TYPE.to_string(),
            Viewing::TYPE.to_string(),
            Rewatching::TYPE.to_string(),
            Pinning::TYPE.to_string(),
        ])
        .collect();
    let query = format!("define\n{}", statements.join("\n"));
    if let Err(refusal) = typeql::parse_query(&query) {
        panic!("TypeQL refused:\n{query}\n{refusal}");
    }
    assert!(query.contains("attribute content-id, sub id;"), "{query}");
    assert!(query.contains("relates viewer as subject"), "{query}");
}
