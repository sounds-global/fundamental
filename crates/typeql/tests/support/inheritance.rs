//! The behaviour every TypeDB backend owes models that inherit: a hierarchy three types deep,
//! relation subtypes whose roles specialise, typed ids and attribute newtypes in queries.
//!
//! Each body is handed a pool on an empty database of its own. A test binary supplies the
//! pool and lists the cases once, with [`inheritance_cases`].

use fundamental_core::model::typeql::DecodeRefusal;
use fundamental_macros::{Attribute, Entity, Identifier, Relation, Subtypes};
use fundamental_typeql::{Query, RelationPlayers, TransactionKind, TypeqlError, TypeqlPool};

/// The supertype of every key: abstract, so nothing owns one that is only a key.
#[derive(Attribute)]
#[attribute(abstract)]
pub struct Key(pub String);

/// The key of a piece of content.
#[derive(Attribute, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[attribute(sub(Key))]
pub struct ContentKey(pub String);

/// A concrete attribute type with a subtype of its own.
#[derive(Attribute, Debug, Clone, PartialEq)]
pub struct Label(pub String);

/// The subtype of a concrete attribute type.
#[derive(Attribute, Debug, Clone, PartialEq)]
#[attribute(sub(Label))]
pub struct Headline(pub String);

/// How well something is rated: a newtype over a number.
#[derive(Attribute, Debug, Clone, Copy, PartialEq)]
pub struct Stars(pub i64);

/// A typed id, stored as the text it wraps.
#[derive(Identifier, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReaderId(pub String);

/// The root of the hierarchy: abstract, with the id every subtype is found by.
#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(abstract, plays(Viewing::viewed, Review::subject))]
pub struct Content {
    #[entity(id)]
    pub id: ContentKey,
    pub title: String,
}

/// The second level.
#[derive(Entity, Debug, Clone, PartialEq)]
pub struct Post {
    #[entity(sub)]
    pub content: Content,
    pub body: String,
    pub stars: Stars,
}

/// The third level.
#[derive(Entity, Debug, Clone, PartialEq)]
pub struct PinnedPost {
    #[entity(sub)]
    pub post: Post,
    pub rank: Option<i64>,
}

/// Another subtype of the root.
#[derive(Entity, Debug, Clone, PartialEq)]
pub struct Page {
    #[entity(sub)]
    pub content: Content,
    pub slug: String,
    pub headline: Option<Headline>,
}

/// Every concrete type under [`Content`].
#[derive(Subtypes, Debug, Clone, PartialEq)]
#[subtypes(of = Content)]
pub enum AnyContent {
    Post(Post),
    Pinned(PinnedPost),
    Page(Page),
}

/// A choice that leaves the posts out.
#[derive(Subtypes, Debug, Clone, PartialEq)]
#[subtypes(of = Content)]
pub enum OnlyPages {
    Page(Page),
}

/// Who reads: found by a typed id.
#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(plays(Viewing::viewer, Rewatching::rewatcher, Endorsement::endorser))]
pub struct Reader {
    #[entity(id)]
    pub id: ReaderId,
    pub label: Label,
}

/// The root relation: abstract, with a role only its subtypes take players for.
#[derive(Relation, Debug, Clone, PartialEq)]
#[relation(abstract)]
pub struct Interaction {
    #[relation(role(Reader), abstract)]
    pub subject: Option<ReaderId>,
    pub at: i64,
}

/// The second level: it narrows the abstract role and adds one of its own.
#[derive(Relation, Debug, Clone, PartialEq)]
pub struct Viewing {
    #[relation(sub)]
    pub interaction: Interaction,
    #[relation(role(Reader), specialises = Interaction::subject)]
    pub viewer: ReaderId,
    #[relation(role(Content))]
    pub viewed: ContentKey,
    pub seconds: Option<i64>,
}

/// The third level: it narrows the role its supertype narrowed, and inherits `viewed`.
#[derive(Relation, Debug, Clone, PartialEq)]
pub struct Rewatching {
    #[relation(sub)]
    pub viewing: Viewing,
    #[relation(role(Reader), specialises = Viewing::viewer)]
    pub rewatcher: ReaderId,
    pub times: i64,
}

/// A viewing, or the rewatching it may be.
#[derive(Subtypes, Debug, Clone, PartialEq)]
#[subtypes(of = Viewing)]
pub enum AnyViewing {
    Once(Viewing),
    Again(Rewatching),
}

/// A concrete relation that relates an abstract role.
#[derive(Relation, Debug, Clone, PartialEq)]
pub struct Review {
    #[relation(role(Reader), abstract)]
    pub party: Option<ReaderId>,
    #[relation(role(Content))]
    pub subject: ContentKey,
    pub stars: Stars,
}

/// The subtype whose role takes the players the abstract one cannot.
#[derive(Relation, Debug, Clone, PartialEq)]
pub struct Endorsement {
    #[relation(sub)]
    pub review: Review,
    #[relation(role(Reader), specialises = Review::party)]
    pub endorser: ReaderId,
}

fn key(id: &str) -> ContentKey {
    ContentKey(id.to_owned())
}

fn reader_id(id: &str) -> ReaderId {
    ReaderId(id.to_owned())
}

fn post(id: &str, title: &str, stars: i64) -> Post {
    Post {
        content: Content {
            id: key(id),
            title: title.to_owned(),
        },
        body: format!("The body of {title}."),
        stars: Stars(stars),
    }
}

fn pinned(id: &str, title: &str, rank: i64) -> PinnedPost {
    PinnedPost {
        post: post(id, title, 5),
        rank: Some(rank),
    }
}

fn page(id: &str, title: &str) -> Page {
    Page {
        content: Content {
            id: key(id),
            title: title.to_owned(),
        },
        slug: id.to_owned(),
        headline: None,
    }
}

fn reader(id: &str, label: &str) -> Reader {
    Reader {
        id: reader_id(id),
        label: Label(label.to_owned()),
    }
}

fn viewing(viewer: &str, viewed: &str, at: i64) -> Viewing {
    Viewing {
        // A viewer is the interaction's subject: the role it plays specialises that one.
        interaction: Interaction {
            subject: Some(reader_id(viewer)),
            at,
        },
        viewer: reader_id(viewer),
        viewed: key(viewed),
        seconds: Some(30),
    }
}

fn rewatching(viewer: &str, viewed: &str, times: i64) -> Rewatching {
    Rewatching {
        viewing: Viewing {
            interaction: Interaction {
                subject: Some(reader_id(viewer)),
                at: 1900,
            },
            viewer: reader_id(viewer),
            viewed: key(viewed),
            seconds: None,
        },
        rewatcher: reader_id(viewer),
        times,
    }
}

/// Defines every model, and stores two readers, a post, a pinned post and a page.
async fn defined(pool: &TypeqlPool) {
    pool.definition()
        .entity::<Content>()
        .entity::<Post>()
        .entity::<PinnedPost>()
        .entity::<Page>()
        .entity::<Reader>()
        .relation::<Interaction>()
        .relation::<Viewing>()
        .relation::<Rewatching>()
        .relation::<Review>()
        .relation::<Endorsement>()
        .define()
        .await
        .expect("the schema is defined, its attribute supertypes with it");
    pool.repository::<Reader>()
        .insert_many(&[reader("ada", "first"), reader("bob", "second")])
        .await
        .expect("readers stored");
    pool.repository::<Post>()
        .insert(&post("c1", "Engines", 3))
        .await
        .expect("post stored");
    pool.repository::<PinnedPost>()
        .insert(&pinned("c2", "Notes", 1))
        .await
        .expect("pinned post stored");
    pool.repository::<Page>()
        .insert(&page("c3", "About"))
        .await
        .expect("page stored");
}

/// Lists every case once, as a test that runs it with the pool `$with_pool` hands it.
///
/// `$with_pool` is an `async fn(impl AsyncFnOnce(TypeqlPool))`: it gives the case a pool on
/// an empty database, and cleans up after it.
macro_rules! inheritance_cases {
    ($with_pool:path) => {
        $crate::support::inheritance::inheritance_cases! {
            @each $with_pool;
            an_entity_three_types_deep_round_trips_by_the_id_it_inherits,
            a_supertype_query_reads_each_instance_as_the_variant_of_its_exact_type,
            a_plain_supertype_read_leaves_out_what_only_a_subtype_owns,
            an_instance_of_a_type_no_variant_lists_is_refused_by_its_type,
            a_subtype_is_queried_by_the_fields_and_roles_it_inherits,
            a_relation_subtype_round_trips_with_inherited_and_specialised_roles,
            a_relation_subtype_is_identified_by_all_its_players_inherited_too,
            a_relation_subtype_is_listed_by_a_role_it_inherits_and_one_it_specialises,
            a_relation_subtype_is_updated_and_deleted_by_its_players,
            a_supertype_relation_read_is_exact_and_all_as_reads_its_subtypes_too,
            a_concrete_attribute_type_has_a_subtype,
            a_concrete_relation_relates_an_abstract_role_its_subtype_plays,
            an_abstract_subtype_of_a_concrete_type_is_refused_by_the_server,
            an_attribute_newtype_is_compared_sorted_and_summed_as_its_value,
            a_typed_id_finds_its_entity_and_plays_its_roles,
            a_player_defined_alone_leaves_roles_their_relations_later_specialise,
        }
    };
    (@each $with_pool:path; $($case:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread")]
            async fn $case() {
                $with_pool($crate::support::inheritance::$case).await;
            }
        )*
    };
}
pub(crate) use inheritance_cases;

pub async fn an_entity_three_types_deep_round_trips_by_the_id_it_inherits(pool: TypeqlPool) {
    defined(&pool).await;
    let pinned_posts = pool.repository::<PinnedPost>();

    let read = pinned_posts.find(&key("c2")).await.expect("read");
    assert_eq!(read, Some(pinned("c2", "Notes", 1)));

    let mut changed = pinned("c2", "Notes, again", 2);
    changed.post.body = "Rewritten.".to_owned();
    pinned_posts.update(&changed).await.expect("updated");
    assert_eq!(
        pinned_posts.find(&key("c2")).await.expect("read"),
        Some(changed)
    );
    assert_eq!(
        pool.repository::<Post>()
            .find(&key("c2"))
            .await
            .expect("read"),
        None,
        "a repository reads the instances of exactly its type"
    );
    assert!(pinned_posts.delete(&key("c2")).await.expect("deleted"));
}

pub async fn a_supertype_query_reads_each_instance_as_the_variant_of_its_exact_type(
    pool: TypeqlPool,
) {
    defined(&pool).await;
    let contents = pool.repository::<Content>();

    let all: Vec<AnyContent> = contents
        .query()
        .sort_by(|content| content.title.asc())
        .all_as()
        .await
        .expect("read");
    assert_eq!(
        all,
        [
            AnyContent::Page(page("c3", "About")),
            AnyContent::Post(post("c1", "Engines", 3)),
            AnyContent::Pinned(pinned("c2", "Notes", 1)),
        ]
    );

    let some: Vec<AnyContent> = contents
        .query()
        .filter(|content| content.title.starts_with("N") | content.id.eq(key("c3")))
        .sort_by(|content| content.title.desc())
        .limit(1)
        .all_as()
        .await
        .expect("read");
    assert_eq!(some, [AnyContent::Pinned(pinned("c2", "Notes", 1))]);
}

pub async fn a_plain_supertype_read_leaves_out_what_only_a_subtype_owns(pool: TypeqlPool) {
    defined(&pool).await;

    let posts: Vec<Post> = pool
        .repository::<Post>()
        .query()
        .sort_by(|post| post.title.asc())
        .all()
        .await
        .expect("read");
    assert_eq!(
        posts,
        [post("c1", "Engines", 3), pinned("c2", "Notes", 1).post],
        "a pinned post is read as the post it is, without its rank"
    );
    assert_eq!(
        pool.repository::<Post>().all().await.expect("read"),
        [post("c1", "Engines", 3)],
        "the repository's own read is of the exact type"
    );
}

pub async fn an_instance_of_a_type_no_variant_lists_is_refused_by_its_type(pool: TypeqlPool) {
    defined(&pool).await;

    let refused = pool
        .repository::<Content>()
        .query()
        .filter(|content| content.id.eq(key("c1")))
        .all_as::<OnlyPages>()
        .await
        .expect_err("a post is no page");
    assert!(
        matches!(
            &refused,
            TypeqlError::Decode {
                entity: "content",
                refusal: DecodeRefusal::UnlistedType { of: "content", found },
            } if found == "post"
        ),
        "{refused:?}"
    );
}

pub async fn a_subtype_is_queried_by_the_fields_and_roles_it_inherits(pool: TypeqlPool) {
    defined(&pool).await;
    pool.relations::<Viewing>()
        .insert(&viewing("ada", "c2", 1843))
        .await
        .expect("stored");
    let pinned_posts = pool.repository::<PinnedPost>();

    let by_inherited = pinned_posts
        .query()
        .filter(|p| p.title.eq("Notes") & p.body.contains("body") & p.rank.gte(1))
        .filter(|p| p.post.content.id.eq(key("c2")) & p.stars.gte(Stars(5)))
        .all()
        .await
        .expect("read");
    assert_eq!(by_inherited, [pinned("c2", "Notes", 1)]);

    let viewed = pinned_posts
        .query()
        .filter(|p| p.viewing_viewed().any(|viewing| viewing.at.eq(1843)))
        .all()
        .await
        .expect("read");
    assert_eq!(viewed, [pinned("c2", "Notes", 1)]);
    let unviewed = pool
        .repository::<Post>()
        .query()
        .filter(|post| !post.viewing_viewed().exists())
        .all()
        .await
        .expect("read");
    assert_eq!(unviewed, [post("c1", "Engines", 3)]);
}

pub async fn a_relation_subtype_round_trips_with_inherited_and_specialised_roles(pool: TypeqlPool) {
    defined(&pool).await;
    let rewatchings = pool.relations::<Rewatching>();
    let again = rewatching("ada", "c1", 3);

    rewatchings.insert(&again).await.expect("stored");

    assert_eq!(
        rewatchings.all().await.expect("read"),
        std::slice::from_ref(&again)
    );
    assert_eq!(rewatchings.count().await.expect("counted"), 1);
    let players = RelationPlayers::of(&again);
    assert_eq!(
        rewatchings.find_by_players(&players).await.expect("read"),
        Some(again)
    );
}

pub async fn a_relation_subtype_is_identified_by_all_its_players_inherited_too(pool: TypeqlPool) {
    defined(&pool).await;
    let rewatchings = pool.relations::<Rewatching>();
    rewatchings
        .insert(&rewatching("ada", "c1", 3))
        .await
        .expect("stored");

    let same = rewatchings.insert(&rewatching("ada", "c1", 9)).await;
    assert!(
        matches!(
            same,
            Err(TypeqlError::DuplicateRelation {
                relation: "rewatching"
            })
        ),
        "{same:?}"
    );
    rewatchings
        .insert(&rewatching("ada", "c2", 1))
        .await
        .expect("another player of the inherited role is another relation");

    let by_hand = RelationPlayers::<Rewatching>::new()
        .player(|roles| roles.rewatcher, &reader_id("ada"))
        .player(|roles| roles.viewed, &key("c2"));
    assert_eq!(
        rewatchings.find_by_players(&by_hand).await.expect("read"),
        Some(rewatching("ada", "c2", 1))
    );
    let nobody = RelationPlayers::<Rewatching>::new()
        .player(|roles| roles.rewatcher, &reader_id("bob"))
        .player(|roles| roles.viewed, &key("c2"));
    assert_eq!(
        rewatchings.find_by_players(&nobody).await.expect("read"),
        None
    );
}

pub async fn a_relation_subtype_is_listed_by_a_role_it_inherits_and_one_it_specialises(
    pool: TypeqlPool,
) {
    defined(&pool).await;
    let rewatchings = pool.relations::<Rewatching>();
    rewatchings
        .insert_many(&[rewatching("ada", "c1", 3), rewatching("bob", "c2", 2)])
        .await
        .expect("stored");

    let of_c1 = rewatchings
        .of_player(|roles| roles.viewed, &key("c1"))
        .await
        .expect("read");
    assert_eq!(of_c1, [rewatching("ada", "c1", 3)]);
    let by_bob = rewatchings
        .of_player(|roles| roles.rewatcher, &reader_id("bob"))
        .await
        .expect("read");
    assert_eq!(by_bob, [rewatching("bob", "c2", 2)]);
    let through_the_supertype = rewatchings
        .of_player(|roles| roles.viewing.viewed, &key("c2"))
        .await
        .expect("read");
    assert_eq!(through_the_supertype, [rewatching("bob", "c2", 2)]);
}

pub async fn a_relation_subtype_is_updated_and_deleted_by_its_players(pool: TypeqlPool) {
    defined(&pool).await;
    let rewatchings = pool.relations::<Rewatching>();
    rewatchings
        .insert_many(&[rewatching("ada", "c1", 3), rewatching("bob", "c1", 1)])
        .await
        .expect("stored");

    let mut changed = rewatching("ada", "c1", 4);
    changed.viewing.seconds = Some(90);
    changed.viewing.interaction.at = 1901;
    rewatchings.update(&changed).await.expect("updated");
    let players = RelationPlayers::of(&changed);
    assert_eq!(
        rewatchings.find_by_players(&players).await.expect("read"),
        Some(changed.clone())
    );

    assert!(rewatchings.remove(&changed).await.expect("removed"));
    assert!(
        !rewatchings
            .delete_by_players(&players)
            .await
            .expect("asked")
    );
    assert_eq!(
        rewatchings.all().await.expect("read"),
        [rewatching("bob", "c1", 1)]
    );
}

pub async fn a_supertype_relation_read_is_exact_and_all_as_reads_its_subtypes_too(
    pool: TypeqlPool,
) {
    defined(&pool).await;
    let viewings = pool.relations::<Viewing>();
    viewings
        .insert(&viewing("ada", "c1", 1843))
        .await
        .expect("stored");
    pool.relations::<Rewatching>()
        .insert(&rewatching("bob", "c2", 2))
        .await
        .expect("stored");

    assert_eq!(
        viewings.all().await.expect("read"),
        [viewing("ada", "c1", 1843)]
    );
    let mut every: Vec<AnyViewing> = viewings.all_as().await.expect("read");
    every.sort_by_key(|viewing| matches!(viewing, AnyViewing::Again(_)));
    assert_eq!(
        every,
        [
            AnyViewing::Once(viewing("ada", "c1", 1843)),
            AnyViewing::Again(rewatching("bob", "c2", 2)),
        ]
    );
}

pub async fn a_concrete_attribute_type_has_a_subtype(pool: TypeqlPool) {
    defined(&pool).await;
    let pages = pool.repository::<Page>();
    let news = Page {
        headline: Some(Headline("Read all about it".to_owned())),
        ..page("c9", "News")
    };

    pages.insert(&news).await.expect("stored");

    assert_eq!(
        pages.find(&key("c9")).await.expect("read"),
        Some(news.clone())
    );
    let found = pages
        .query()
        .filter(|page| page.headline.eq("Read all about it"))
        .all()
        .await
        .expect("read");
    assert_eq!(found, [news]);
    let labelled = pool
        .repository::<Reader>()
        .query()
        .filter(|reader| reader.label.starts_with("fir") & reader.label.lt("second"))
        .all()
        .await
        .expect("read");
    assert_eq!(labelled, [reader("ada", "first")]);
}

pub async fn a_concrete_relation_relates_an_abstract_role_its_subtype_plays(pool: TypeqlPool) {
    defined(&pool).await;
    let reviews = pool.relations::<Review>();
    let endorsements = pool.relations::<Endorsement>();
    let review = Review {
        party: None,
        subject: key("c1"),
        stars: Stars(4),
    };
    let endorsement = Endorsement {
        review: Review {
            party: Some(reader_id("ada")),
            subject: key("c2"),
            stars: Stars(5),
        },
        endorser: reader_id("ada"),
    };

    reviews.insert(&review).await.expect("stored");
    endorsements.insert(&endorsement).await.expect("stored");

    assert_eq!(
        reviews.all().await.expect("read"),
        std::slice::from_ref(&review)
    );
    assert_eq!(
        reviews
            .find_by_players(&RelationPlayers::of(&review))
            .await
            .expect("read"),
        Some(review.clone())
    );
    assert_eq!(endorsements.all().await.expect("read"), [endorsement]);

    let with_a_party = Review {
        party: Some(reader_id("bob")),
        ..review
    };
    let refused = reviews.insert(&with_a_party).await;
    assert!(
        refused.is_err(),
        "an abstract role takes no player itself: {refused:?}"
    );
}

/// Runs `text` as a schema query, and says whether it was accepted and committed.
async fn defines(pool: &TypeqlPool, text: &str) -> bool {
    let tx = pool
        .begin(TransactionKind::Schema)
        .await
        .expect("a schema transaction");
    match tx.query(&Query::new(text)).await {
        Ok(_) => tx.commit().await.is_ok(),
        Err(_) => {
            let _ = tx.rollback().await;
            false
        }
    }
}

pub async fn an_abstract_subtype_of_a_concrete_type_is_refused_by_the_server(pool: TypeqlPool) {
    assert!(
        defines(
            &pool,
            "define attribute tag, value string; attribute topic sub tag; \
             entity thing, owns tag; relation bond, relates part @abstract, relates other;"
        )
        .await,
        "a concrete attribute type has a subtype, and a concrete relation an abstract role"
    );
    for refused in [
        "define attribute kind @abstract, sub tag;",
        "define entity sort @abstract, sub thing;",
        "define relation tie @abstract, sub bond;",
    ] {
        assert!(
            !defines(&pool, refused).await,
            "an abstract subtype of a concrete type: {refused}"
        );
    }
}

pub async fn an_attribute_newtype_is_compared_sorted_and_summed_as_its_value(pool: TypeqlPool) {
    defined(&pool).await;
    let posts = pool.repository::<Post>();
    posts.insert(&post("c4", "Looms", 1)).await.expect("stored");

    let rated: Vec<Post> = posts
        .query()
        .filter(|p| p.stars.gte(Stars(3)) & p.stars.lt(9))
        .sort_by(|p| p.stars.desc())
        .all()
        .await
        .expect("read");
    assert_eq!(
        rated,
        [pinned("c2", "Notes", 1).post, post("c1", "Engines", 3)]
    );
    let total = posts
        .query()
        .aggregate(|p| p.stars.sum())
        .await
        .expect("summed");
    assert_eq!(total, 9);

    let by_key: Vec<Post> = posts
        .query()
        .filter(|p| p.id.starts_with("c") & p.id.gt("c1") & p.id.ne(key("c4")))
        .all()
        .await
        .expect("read");
    assert_eq!(by_key, [pinned("c2", "Notes", 1).post]);
}

pub async fn a_player_defined_alone_leaves_roles_their_relations_later_specialise(
    pool: TypeqlPool,
) {
    pool.define::<Reader>()
        .await
        .expect("the roles of three relation subtypes are declared with it");
    pool.define::<Content>()
        .await
        .expect("a role of a relation already declared is added to it");

    defined(&pool).await;
    let whole = pool.schema().await.expect("the schema");
    for declared in [
        "relates viewer as subject @card(1..1)",
        "relates rewatcher as viewer @card(1..1)",
        "relates endorser as party @card(1..1)",
        "relates viewed @card(1..1)",
        "sub viewing",
        "sub review",
    ] {
        assert!(
            whole.contains(declared),
            "{declared} is missing from {whole}"
        );
    }

    let rewatchings = pool.relations::<Rewatching>();
    let again = rewatching("ada", "c1", 3);
    rewatchings.insert(&again).await.expect("stored");
    assert_eq!(
        rewatchings.all().await.expect("read"),
        std::slice::from_ref(&again)
    );
}

pub async fn a_typed_id_finds_its_entity_and_plays_its_roles(pool: TypeqlPool) {
    defined(&pool).await;
    let readers = pool.repository::<Reader>();

    assert_eq!(
        readers.find(&reader_id("ada")).await.expect("read"),
        Some(reader("ada", "first"))
    );
    let after_ada: Vec<Reader> = readers
        .query()
        .filter(|r| r.id.gt(reader_id("ada")) & r.id.contains("o"))
        .sort_by(|r| r.id.asc())
        .all()
        .await
        .expect("read");
    assert_eq!(after_ada, [reader("bob", "second")]);

    let viewings = pool.relations::<Viewing>();
    viewings
        .insert(&viewing("bob", "c3", 1843))
        .await
        .expect("stored");
    let of_bob = viewings
        .of_player(|roles| roles.viewer, &reader_id("bob"))
        .await
        .expect("read");
    assert_eq!(of_bob, [viewing("bob", "c3", 1843)]);
}
