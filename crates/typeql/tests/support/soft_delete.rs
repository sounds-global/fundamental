//! The behaviour every TypeDB backend owes a soft-deletable model, as bodies that take a pool.
//!
//! Each body is handed a pool on an empty database of its own. A test binary supplies the
//! pool and lists the cases once, with [`soft_delete_cases`].

use chrono::{DateTime, Utc};
use fundamental_core::Error as _;
use fundamental_core::model::typeql::Value;
use fundamental_db::{
    KeyedRepositoryTransaction, RepositoryTransaction, RepositoryTransactionSoftDelete,
    Transaction, Transactional,
};
use fundamental_macros::{Entity, Relation};
use fundamental_typeql::{
    Concept, EntityQuery, Query, RelationPlayers, Snapshot, Stream, TransactionKind, TypeqlError,
    TypeqlPool, TypeqlRelationRepository, TypeqlRepository, TypeqlResult, function, typeql,
};
use uuid::Uuid;

/// A soft-deletable entity, with a value no two may share.
#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(soft_delete, plays(Authorship::author, Review::reviewer))]
pub struct Author {
    #[entity(id)]
    pub id: Uuid,
    pub name: String,
    #[entity(unique)]
    pub handle: String,
    pub books: i64,
}

/// A subtype, soft-deleted by the marker its supertype declares.
#[derive(Entity, Debug, Clone, PartialEq)]
pub struct Essayist {
    #[entity(sub)]
    pub author: Author,
    pub essays: i64,
}

/// An entity that is only ever removed.
#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(plays(Authorship::book, Review::book))]
pub struct Book {
    #[entity(id)]
    pub id: String,
    pub title: String,
}

/// A soft-deletable relation with a key.
#[derive(Relation, Debug, Clone, PartialEq)]
#[relation(soft_delete)]
pub struct Authorship {
    #[relation(id)]
    pub id: Uuid,
    #[relation(role(Author))]
    pub author: Uuid,
    #[relation(role(Book))]
    pub book: String,
    pub share: i64,
}

/// A soft-deletable relation identified by its players.
#[derive(Relation, Debug, Clone, PartialEq)]
#[relation(soft_delete)]
pub struct Review {
    #[relation(role(Author))]
    pub reviewer: Uuid,
    #[relation(role(Book))]
    pub book: String,
    pub stars: i64,
}

/// The authorships of `author` that a default read keeps.
#[function]
fn kept_authorships(author: &Author) -> Stream<Authorship> {
    typeql! {
        match
            $w isa {Authorship}, links ({Authorship::author}: $author);
            {Authorship::alive($w)};
        return { $w };
    }
}

/// What every case starts with: Ada wrote Engines (a share of 100) and most of Notes (60), Bob
/// the rest of Notes (40).
pub struct Library {
    pub ada: Author,
    pub bob: Author,
    pub engines: Book,
    pub notes: Book,
    pub ada_engines: Authorship,
    pub ada_notes: Authorship,
    pub bob_notes: Authorship,
}

fn author(name: &str, books: i64) -> Author {
    Author {
        id: Uuid::new_v4(),
        name: name.to_owned(),
        handle: name.to_lowercase(),
        books,
    }
}

fn book(title: &str) -> Book {
    Book {
        id: title.to_lowercase(),
        title: title.to_owned(),
    }
}

fn authorship(author: &Author, book: &Book, share: i64) -> Authorship {
    Authorship {
        id: Uuid::new_v4(),
        author: author.id,
        book: book.id.clone(),
        share,
    }
}

/// The moment every case deletes at.
fn then() -> DateTime<Utc> {
    DateTime::from_timestamp(1_700_000_000, 0).expect("a moment")
}

/// The moment every case deletes at, as TypeDB holds it.
fn stamped() -> Value {
    Value::DatetimeTz(then().fixed_offset())
}

/// Defines every model, and stores the library.
async fn library(pool: &TypeqlPool) -> Library {
    pool.definition()
        .entity::<Author>()
        .entity::<Essayist>()
        .entity::<Book>()
        .relation::<Authorship>()
        .relation::<Review>()
        .function::<kept_authorships>()
        .define()
        .await
        .expect("the schema is defined");
    let (ada, bob) = (author("Ada", 2), author("Bob", 1));
    let (engines, notes) = (book("Engines"), book("Notes"));
    let library = Library {
        ada_engines: authorship(&ada, &engines, 100),
        ada_notes: authorship(&ada, &notes, 60),
        bob_notes: authorship(&bob, &notes, 40),
        ada,
        bob,
        engines,
        notes,
    };
    let authors = [library.ada.clone(), library.bob.clone()];
    let stored = pool.repository::<Author>().insert_many(&authors).await;
    stored.expect("authors stored");
    let books = [library.engines.clone(), library.notes.clone()];
    let stored = pool.repository::<Book>().insert_many(&books).await;
    stored.expect("books stored");
    let authorships = [
        library.ada_engines.clone(),
        library.ada_notes.clone(),
        library.bob_notes.clone(),
    ];
    let stored = pool
        .relations::<Authorship>()
        .insert_many(&authorships)
        .await;
    stored.expect("authorships stored");
    library
}

/// The library, with Ada soft-deleted at [`then`].
async fn library_without_ada(pool: &TypeqlPool) -> Library {
    let library = library(pool).await;
    let authors = pool.repository::<Author>();
    let deleted = authors.soft_delete_at(&library.ada.id, then()).await;
    assert!(deleted.expect("soft-deleted"), "this call deleted her");
    library
}

/// The values `variable` takes in the answers of `query`.
async fn values(pool: &TypeqlPool, query: &'static str, variable: &str) -> Vec<Value> {
    let rows = pool
        .transaction(async |tx| tx.query(&Query::new(query)).await)
        .await
        .unwrap_or_else(|error: TypeqlError| panic!("`{query}` failed: {error:?}"))
        .into_rows();
    rows.iter()
        .map(|row| match row.get(variable) {
            Some(Concept::Attribute { value, .. } | Concept::Value(value)) => value.clone(),
            other => panic!("`${variable}` is no value: {other:?}"),
        })
        .collect()
}

/// Every moment an author is marked as deleted at.
async fn author_stamps(pool: &TypeqlPool) -> Vec<Value> {
    let marked = "match $e isa author, has author-deleted-at $d; select $d;";
    values(pool, marked, "d").await
}

fn names<const N: usize>(names: [&str; N]) -> Vec<String> {
    names.map(str::to_owned).to_vec()
}

/// What a repository reads: the instance asked for, whether it exists, how many there are, and
/// what tells each of them apart, in order.
type Seen<T> = (Option<T>, bool, u64, Vec<T>);

/// What `authors` reads of the author `id` and of all of them, each by name.
async fn seen(authors: &TypeqlRepository<'_, Author>, id: &Uuid) -> Seen<String> {
    let found = authors.find(id).await.expect("read");
    let exists = authors.exists(id).await.expect("asked");
    let count = authors.count().await.expect("counted");
    let all = authors.all().await.expect("read");
    let mut all: Vec<_> = all.into_iter().map(|author| author.name).collect();
    all.sort();
    (found.map(|author| author.name), exists, count, all)
}

/// What `authorships` reads of the authorship `id` and of all of them, each by its share.
async fn seen_shares(
    authorships: &TypeqlRelationRepository<'_, Authorship>,
    id: &Uuid,
) -> Seen<i64> {
    let found = authorships.find(id).await.expect("read");
    let exists = authorships.exists(id).await.expect("asked");
    let count = authorships.count().await.expect("counted");
    let all = authorships.all().await.expect("read");
    (found.map(|one| one.share), exists, count, shares(all))
}

/// The shares of `authorships`, least first.
fn shares(authorships: Vec<Authorship>) -> Vec<i64> {
    let mut shares: Vec<_> = authorships.into_iter().map(|one| one.share).collect();
    shares.sort_unstable();
    shares
}

/// The titles of the books `query` answers, in order.
async fn titles(query: EntityQuery<'_, (Book,)>) -> Vec<String> {
    let books = query.sort_by(|b| b.title.asc()).all().await;
    let books = books.expect("queried");
    books.into_iter().map(|book| book.title).collect()
}

fn code<T: std::fmt::Debug>(result: TypeqlResult<T>) -> &'static str {
    result.expect_err("refused").error_code()
}

fn is_unique_violation(result: TypeqlResult<()>) -> bool {
    matches!(result, Err(TypeqlError::UniqueViolation { .. }))
}

/// Lists every case once, as a test that runs it with the pool `$with_pool` hands it.
///
/// `$with_pool` is an `async fn(impl AsyncFnOnce(TypeqlPool))`: it gives the case a pool on
/// an empty database, and cleans up after it.
macro_rules! soft_delete_cases {
    ($with_pool:path) => {
        $crate::support::soft_delete::soft_delete_cases! {
            @each $with_pool;
            a_soft_deleted_entity_is_left_out_of_every_read,
            a_soft_deleted_entity_is_read_with_the_deleted_and_among_only_the_deleted,
            a_soft_delete_stamps_the_moment_it_was_given_in_utc,
            a_soft_delete_by_the_clock_stamps_a_moment_of_the_call,
            soft_deleting_twice_deletes_once_and_keeps_the_first_moment,
            a_restored_entity_is_read_again_and_owns_no_marker,
            a_soft_deleted_entity_still_holds_its_key_and_its_unique_values,
            an_update_does_not_find_a_soft_deleted_entity_and_never_restores_one,
            a_hard_delete_and_a_purge_remove_a_soft_deleted_entity,
            a_model_that_is_not_soft_deletable_refuses_a_soft_delete,
            the_generic_soft_delete_traits_delete_once_and_hide,
            the_generic_soft_delete_traits_restore_and_purge,
            a_soft_delete_in_a_rolled_back_transaction_deletes_nothing,
            a_subtype_is_soft_deleted_by_the_marker_its_supertype_declares,
            a_soft_deleted_relation_is_left_out_of_every_read,
            a_soft_deleted_relation_is_read_with_the_deleted_and_among_only_the_deleted,
            a_soft_deleted_relation_is_restored_and_purged_by_its_key,
            a_keyless_relation_is_soft_deleted_by_its_players_and_still_holds_them,
            a_keyless_relation_is_restored_and_purged_by_its_players,
            a_relation_is_hidden_while_one_of_its_players_is_soft_deleted,
            an_update_does_not_find_a_soft_deleted_relation_and_keeps_its_marker,
            a_typed_query_leaves_the_soft_deleted_out_of_its_answers_and_counts,
            a_typed_query_does_not_traverse_through_a_soft_deleted_relation,
            a_typed_query_does_not_traverse_to_a_soft_deleted_entity,
            a_typed_query_does_not_join_the_soft_deleted,
            a_typed_query_reads_the_soft_deleted_when_asked,
            a_typed_query_of_only_the_deleted_reads_what_they_lead_to_whole,
            a_written_query_that_asks_for_the_alive_reads_what_a_typed_query_reads,
            a_written_query_that_asks_for_the_deleted_reads_what_only_deleted_reads,
            a_written_query_hides_a_subtype_by_the_marker_it_inherits,
            a_written_query_hides_a_relation_by_its_marker_and_by_a_deleted_player,
            a_written_query_asks_for_the_alive_inside_a_not_and_an_or,
            a_function_asks_for_the_alive_as_a_written_query_does,
        }
    };
    (@each $with_pool:path; $($case:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread")]
            async fn $case() {
                $with_pool($crate::support::soft_delete::$case).await;
            }
        )*
    };
}
pub(crate) use soft_delete_cases;

pub async fn a_soft_deleted_entity_is_left_out_of_every_read(pool: TypeqlPool) {
    let library = library_without_ada(&pool).await;
    let authors = pool.repository::<Author>();

    let of_ada = seen(&authors, &library.ada.id).await;
    let of_bob = seen(&authors, &library.bob.id).await;

    assert_eq!(of_ada, (None, false, 1, names(["Bob"])));
    let bob = Some("Bob".to_owned());
    assert_eq!(of_bob, (bob, true, 1, names(["Bob"])), "he is untouched");
}

pub async fn a_soft_deleted_entity_is_read_with_the_deleted_and_among_only_the_deleted(
    pool: TypeqlPool,
) {
    let library = library_without_ada(&pool).await;
    let authors = pool.repository::<Author>();
    let ada = Some("Ada".to_owned());

    let found = authors.find_with_deleted(&library.ada.id).await;
    assert_eq!(found.expect("read"), Some(library.ada.clone()));
    let with = seen(&authors.with_deleted(), &library.ada.id).await;
    assert_eq!(with, (ada.clone(), true, 2, names(["Ada", "Bob"])));
    let only = authors.only_deleted();
    let of_ada = seen(&only, &library.ada.id).await;
    assert_eq!(of_ada, (ada, true, 1, names(["Ada"])));
    let of_bob = seen(&only, &library.bob.id).await;
    assert_eq!(of_bob, (None, false, 1, names(["Ada"])));
}

pub async fn a_soft_delete_stamps_the_moment_it_was_given_in_utc(pool: TypeqlPool) {
    library_without_ada(&pool).await;

    assert_eq!(author_stamps(&pool).await, [stamped()]);
}

pub async fn a_soft_delete_by_the_clock_stamps_a_moment_of_the_call(pool: TypeqlPool) {
    let library = library(&pool).await;
    let authors = pool.repository::<Author>();
    let before = Utc::now();

    let soft_deleted = authors.soft_delete(&library.ada.id).await;
    soft_deleted.expect("soft-deleted");

    let after = Utc::now();
    let stamps = author_stamps(&pool).await;
    let [Value::DatetimeTz(stamp)] = stamps.as_slice() else {
        panic!("one moment with a zone: {stamps:?}");
    };
    // TypeDB keeps nanoseconds, so the moment comes back as it was sent.
    let in_utc = stamp.offset().local_minus_utc() == 0;
    assert!(in_utc && before <= *stamp && *stamp <= after, "{stamp}");
}

pub async fn soft_deleting_twice_deletes_once_and_keeps_the_first_moment(pool: TypeqlPool) {
    let library = library_without_ada(&pool).await;
    let authors = pool.repository::<Author>();
    let later = then() + chrono::Duration::days(1);

    let again = authors.soft_delete_at(&library.ada.id, later).await;
    let nobody = authors.soft_delete_at(&Uuid::new_v4(), later).await;

    let deleted = (again.expect("asked"), nobody.expect("asked"));
    assert_eq!(deleted, (false, false), "deleted already, and nobody");
    assert_eq!(author_stamps(&pool).await, [stamped()]);
}

pub async fn a_restored_entity_is_read_again_and_owns_no_marker(pool: TypeqlPool) {
    let library = library_without_ada(&pool).await;
    let authors = pool.repository::<Author>();
    let id = library.ada.id;

    let restored = authors.restore(&id).await.expect("restored");

    let ada = Some("Ada".to_owned());
    let read = seen(&authors, &id).await;
    assert_eq!(
        (restored, read),
        (true, (ada, true, 2, names(["Ada", "Bob"])))
    );
    let markers = values(&pool, "match $d isa author-deleted-at; select $d;", "d").await;
    assert_eq!(markers, [], "no marker is left");
    let again = authors.restore(&id).await.expect("asked");
    let nobody = authors.restore(&Uuid::new_v4()).await.expect("asked");
    let deleted = authors.soft_delete_at(&id, then()).await.expect("asked");
    // She is stored, deleted or not; nobody else is; and she is deleted once more.
    assert_eq!((again, nobody, deleted), (true, false, true));
}

pub async fn a_soft_deleted_entity_still_holds_its_key_and_its_unique_values(pool: TypeqlPool) {
    let library = library_without_ada(&pool).await;
    let authors = pool.repository::<Author>();
    let mut twin = author("Twin", 0);
    twin.id = library.ada.id;
    let mut namesake = author("Namesake", 0);
    namesake.handle.clone_from(&library.ada.handle);

    let same_key = is_unique_violation(authors.insert(&twin).await);
    let same_handle = is_unique_violation(authors.insert(&namesake).await);

    let stored = authors.with_deleted().count().await.expect("counted");
    assert_eq!((same_key, same_handle, stored), (true, true, 2));
}

pub async fn an_update_does_not_find_a_soft_deleted_entity_and_never_restores_one(
    pool: TypeqlPool,
) {
    let library = library_without_ada(&pool).await;
    let authors = pool.repository::<Author>();
    let mut renamed = library.ada.clone();
    renamed.name = "Ada Lovelace".to_owned();

    let refused = authors.update(&renamed).await.expect_err("deleted");
    assert!(
        matches!(refused, TypeqlError::NotFound { entity: "author" }),
        "{refused:?}"
    );
    let updated = authors.with_deleted().update(&renamed).await;
    updated.expect("updated with the deleted");

    let live = authors.find(&renamed.id).await.expect("read");
    let kept = authors.find_with_deleted(&renamed.id).await.expect("read");
    assert_eq!((live, kept), (None, Some(renamed)), "deleted still");
    assert_eq!(author_stamps(&pool).await, [stamped()]);
}

pub async fn a_hard_delete_and_a_purge_remove_a_soft_deleted_entity(pool: TypeqlPool) {
    let library = library_without_ada(&pool).await;
    let authorships = pool.relations::<Authorship>();
    // An authorship cannot outlive its author.
    let purged = authorships.purge(&library.ada_engines.id).await;
    purged.expect("purged");
    let purged = authorships.purge(&library.ada_notes.id).await;
    purged.expect("purged");
    let authors = pool.repository::<Author>();

    let deleted = authors.delete(&library.ada.id).await.expect("deleted");
    let again = authors.purge(&library.ada.id).await.expect("asked");

    let left = authors.with_deleted().count().await.expect("counted");
    assert_eq!((deleted, again, left), (true, false, 1));
    let markers = values(&pool, "match $d isa author-deleted-at; select $d;", "d").await;
    assert_eq!(markers, [], "the marker went with her");
}

pub async fn a_model_that_is_not_soft_deletable_refuses_a_soft_delete(pool: TypeqlPool) {
    let library = library(&pool).await;
    let books = pool.repository::<Book>();
    let id = &library.engines.id;

    let only = books.only_deleted();
    let refused = [
        code(books.soft_delete(id).await),
        code(books.restore(id).await),
        code(only.count().await),
        code(only.query().count().await),
    ];
    assert_eq!(refused, ["TYPEQL_030"; 4]);

    let with = books.with_deleted().count().await.expect("counted");
    let found = books.find_with_deleted(id).await.expect("read");
    let count = books.count().await.expect("counted");
    assert_eq!((with, found, count), (2, Some(library.engines.clone()), 2));
}

pub async fn the_generic_soft_delete_traits_delete_once_and_hide(pool: TypeqlPool) {
    let library = library(&pool).await;
    let ada = library.ada;
    let mut tx = Transactional::begin(&pool, Snapshot).await.expect("begun");

    let deleted = RepositoryTransactionSoftDelete::<Author, _>::soft_delete(&mut tx, &ada.id);
    let deleted = deleted.await.expect("soft-deleted");
    let again = RepositoryTransactionSoftDelete::<Author, _>::soft_delete(&mut tx, &ada.id);
    let again = again.await.expect("asked");
    let hidden: Option<Author> = tx.find(&ada.id).await.expect("read");
    let kept: Option<Author> = tx.find_with_deleted(&ada.id).await.expect("read");
    let absent: Option<Author> = tx.insert_if_absent(&ada).await.expect("asked");
    Transaction::commit(tx).await.expect("committed");

    // Deleted once, hidden, kept, and not absent: her key is held.
    let expected = (true, false, None, Some(ada), None);
    assert_eq!((deleted, again, hidden, kept, absent), expected);
    assert_eq!(author_stamps(&pool).await.len(), 1);
}

pub async fn the_generic_soft_delete_traits_restore_and_purge(pool: TypeqlPool) {
    let library = library_without_ada(&pool).await;
    let (ada, bob) = (library.ada, library.bob);
    let mut tx = Transactional::begin(&pool, Snapshot).await.expect("begun");

    let restored = RepositoryTransactionSoftDelete::<Author, _>::restore(&mut tx, &ada.id);
    let restored = restored.await.expect("restored");
    let found: Option<Author> = tx.find(&ada.id).await.expect("read");
    // Bob wrote nothing alone, but his authorship cannot outlive him: the purge is rolled back.
    let purged = RepositoryTransactionSoftDelete::<Author, _>::purge(&mut tx, &bob.id);
    let purged = purged.await.expect("purged");
    Transaction::rollback(tx).await.expect("rolled back");

    assert_eq!((restored, found, purged), (true, Some(ada), true));
    let authors = pool.repository::<Author>();
    let kept = authors.only_deleted().count().await.expect("counted");
    assert_eq!(kept, 1, "the restore was rolled back with it");
}

pub async fn a_soft_delete_in_a_rolled_back_transaction_deletes_nothing(pool: TypeqlPool) {
    let library = library(&pool).await;
    let tx = pool.begin(TransactionKind::Write).await.expect("begun");
    let authors = tx.repository::<Author>();

    let deleted = authors.soft_delete_at(&library.ada.id, then()).await;
    let inside = authors.count().await.expect("counted");
    assert_eq!((deleted.expect("soft-deleted"), inside), (true, 1));
    tx.rollback().await.expect("rolled back");

    let authors = pool.repository::<Author>();
    let live = authors.count().await.expect("counted");
    let deleted = authors.only_deleted().count().await.expect("counted");
    assert_eq!((live, deleted), (2, 0));
}

pub async fn a_subtype_is_soft_deleted_by_the_marker_its_supertype_declares(pool: TypeqlPool) {
    library(&pool).await;
    let essayists = pool.repository::<Essayist>();
    let cy = Essayist {
        author: author("Cy", 0),
        essays: 7,
    };
    essayists.insert(&cy).await.expect("stored");
    let id = cy.author.id;
    let everyone = pool.repository::<Author>().query();

    let deleted = essayists.soft_delete_at(&id, then()).await;

    assert!(deleted.expect("soft-deleted"));
    let live = essayists.find(&id).await.expect("read");
    let count = essayists.count().await.expect("counted");
    // A query of the supertype matches its subtypes, and leaves it out too.
    let of_all = everyone.count().await.expect("counted");
    let kept = essayists.find_with_deleted(&id).await.expect("read");
    assert_eq!((live, count, of_all, kept), (None, 0, 2, Some(cy.clone())));
    let marked = "match $e isa essayist, has author-deleted-at $d; select $d;";
    assert_eq!(values(&pool, marked, "d").await, [stamped()]);
    let restored = essayists.restore(&id).await.expect("restored");
    let found = essayists.find(&id).await.expect("read");
    assert_eq!((restored, found), (true, Some(cy)));
}

pub async fn a_soft_deleted_relation_is_left_out_of_every_read(pool: TypeqlPool) {
    let library = library(&pool).await;
    let authorships = pool.relations::<Authorship>();
    let id = library.ada_notes.id;

    let deleted = authorships.soft_delete_at(&id, then()).await;

    let read = seen_shares(&authorships, &id).await;
    let deleted = deleted.expect("soft-deleted");
    assert_eq!((deleted, read), (true, (None, false, 2, vec![40, 100])));
    let of_ada = authorships.of_player(|roles| roles.author, &library.ada.id);
    let of_notes = authorships.of_player(|roles| roles.book, &library.notes.id);
    let of_ada = shares(of_ada.await.expect("read"));
    let of_notes = shares(of_notes.await.expect("read"));
    assert_eq!((of_ada, of_notes), (vec![100], vec![40]));
    let authors = pool.repository::<Author>();
    assert_eq!(
        authors.count().await.expect("counted"),
        2,
        "its players stay"
    );
}

pub async fn a_soft_deleted_relation_is_read_with_the_deleted_and_among_only_the_deleted(
    pool: TypeqlPool,
) {
    let library = library(&pool).await;
    let authorships = pool.relations::<Authorship>();
    let id = library.ada_notes.id;
    let deleted = authorships.soft_delete_at(&id, then()).await;
    deleted.expect("soft-deleted");

    let found = authorships.find_with_deleted(&id).await.expect("read");
    assert_eq!(found, Some(library.ada_notes.clone()));
    let with = seen_shares(&authorships.with_deleted(), &id).await;
    assert_eq!(with, (Some(60), true, 3, vec![40, 60, 100]));
    let only = seen_shares(&authorships.only_deleted(), &id).await;
    assert_eq!(only, (Some(60), true, 1, vec![60]));
    let marked = "match $r isa authorship, has authorship-deleted-at $d; select $d;";
    assert_eq!(values(&pool, marked, "d").await, [stamped()]);
}

pub async fn a_soft_deleted_relation_is_restored_and_purged_by_its_key(pool: TypeqlPool) {
    let library = library(&pool).await;
    let authorships = pool.relations::<Authorship>();
    let id = library.ada_notes.id;
    let deleted = authorships.soft_delete_at(&id, then()).await;
    deleted.expect("soft-deleted");

    let again = authorships
        .soft_delete_at(&id, then())
        .await
        .expect("asked");
    let twin = Authorship {
        id,
        ..authorship(&library.bob, &library.engines, 1)
    };
    let held = is_unique_violation(authorships.insert(&twin).await);
    assert_eq!((again, held), (false, true), "deleted once, its key held");

    let restored = authorships.restore(&id).await.expect("restored");
    let found = authorships.find(&id).await.expect("read");
    let nothing = authorships.restore(&Uuid::new_v4()).await.expect("asked");
    let expected = (true, Some(library.ada_notes.clone()), false);
    assert_eq!((restored, found, nothing), expected);

    let deleted = authorships
        .soft_delete_at(&id, then())
        .await
        .expect("asked");
    let purged = authorships.purge(&id).await.expect("purged");
    let left = authorships.with_deleted().count().await.expect("counted");
    assert_eq!((deleted, purged, left), (true, true, 2));
}

/// Bob's review of Engines, stored.
async fn a_review(pool: &TypeqlPool, library: &Library) -> Review {
    let review = Review {
        reviewer: library.bob.id,
        book: library.engines.id.clone(),
        stars: 5,
    };
    let stored = pool.relations::<Review>().insert(&review).await;
    stored.expect("stored");
    review
}

pub async fn a_keyless_relation_is_soft_deleted_by_its_players_and_still_holds_them(
    pool: TypeqlPool,
) {
    let library = library(&pool).await;
    let review = a_review(&pool, &library).await;
    let reviews = pool.relations::<Review>();
    let players = RelationPlayers::of(&review);

    let deleted = reviews.soft_delete_by_players_at(&players, then()).await;
    let again = reviews.soft_delete_by_players(&players).await;

    let deleted = (deleted.expect("soft-deleted"), again.expect("asked"));
    assert_eq!(deleted, (true, false), "deleted once");
    let live = reviews.find_by_players(&players).await.expect("read");
    let count = reviews.count().await.expect("counted");
    let with = reviews.with_deleted();
    let kept = with.find_by_players(&players).await.expect("read");
    assert_eq!((live, count, kept), (None, 0, Some(review.clone())));
    let refused = reviews
        .insert(&review)
        .await
        .expect_err("its players are held");
    assert!(
        matches!(
            refused,
            TypeqlError::DuplicateRelation { relation: "review" }
        ),
        "{refused:?}"
    );
}

pub async fn a_keyless_relation_is_restored_and_purged_by_its_players(pool: TypeqlPool) {
    let library = library(&pool).await;
    let review = a_review(&pool, &library).await;
    let reviews = pool.relations::<Review>();
    let players = RelationPlayers::of(&review);
    let deleted = reviews.soft_delete_by_players_at(&players, then()).await;
    deleted.expect("soft-deleted");

    let restored = reviews.restore_by_players(&players).await;

    let found = reviews.find_by_players(&players).await.expect("read");
    assert_eq!((restored.expect("restored"), found), (true, Some(review)));
    let deleted = reviews.soft_delete_by_players_at(&players, then()).await;
    let purged = reviews.purge_by_players(&players).await;
    let left = reviews.with_deleted().count().await.expect("counted");
    let removed = (deleted.expect("asked"), purged.expect("purged"), left);
    assert_eq!(removed, (true, true, 0));
}

pub async fn a_relation_is_hidden_while_one_of_its_players_is_soft_deleted(pool: TypeqlPool) {
    let library = library_without_ada(&pool).await;
    let authorships = pool.relations::<Authorship>();
    let id = library.ada_engines.id;

    let read = seen_shares(&authorships, &id).await;
    assert_eq!(read, (None, false, 1, vec![40]));
    let of_engines = authorships.of_player(|roles| roles.book, &library.engines.id);
    assert_eq!(of_engines.await.expect("read"), []);

    let with = seen_shares(&authorships.with_deleted(), &id).await;
    assert_eq!(with, (Some(100), true, 3, vec![40, 60, 100]));
    // No authorship is deleted itself.
    let only = authorships.only_deleted().count().await.expect("counted");
    let authors = pool.repository::<Author>();
    let restored = authors.restore(&library.ada.id).await.expect("restored");
    let again = authorships.count().await.expect("counted");
    assert_eq!((only, restored, again), (0, true, 3));
}

pub async fn an_update_does_not_find_a_soft_deleted_relation_and_keeps_its_marker(
    pool: TypeqlPool,
) {
    let library = library(&pool).await;
    let authorships = pool.relations::<Authorship>();
    let deleted = authorships
        .soft_delete_at(&library.ada_notes.id, then())
        .await;
    deleted.expect("soft-deleted");
    let mut changed = library.ada_notes.clone();
    changed.share = 70;
    changed.book.clone_from(&library.engines.id);

    let refused = authorships.update(&changed).await.expect_err("deleted");
    assert!(
        matches!(
            refused,
            TypeqlError::NotFound {
                entity: "authorship"
            }
        ),
        "{refused:?}"
    );
    let updated = authorships.with_deleted().update(&changed).await;
    updated.expect("updated with the deleted");

    let live = authorships.find(&changed.id).await.expect("read");
    let kept = authorships.find_with_deleted(&changed.id).await;
    let kept = kept.expect("read");
    assert_eq!((live, kept), (None, Some(changed)), "deleted still");
}

pub async fn a_typed_query_leaves_the_soft_deleted_out_of_its_answers_and_counts(pool: TypeqlPool) {
    let library = library_without_ada(&pool).await;
    let query = pool.repository::<Author>().query();

    let all = query.all().await.expect("queried");
    let count = query.count().await.expect("counted");
    // Ada's two books are not counted.
    let written = query.aggregate(|a| a.books.sum()).await.expect("summed");
    let by_name = query.group_by(|a| &a.name).count().all().await;
    let named = query.filter(|a| a.name.eq("Ada")).first().await;

    assert_eq!((all, count, written), (vec![library.bob], 1, 1));
    assert_eq!(by_name.expect("grouped"), [("Bob".to_owned(), 1)]);
    assert_eq!(named.expect("queried"), None);
}

pub async fn a_typed_query_does_not_traverse_through_a_soft_deleted_relation(pool: TypeqlPool) {
    let library = library(&pool).await;
    let books = pool.repository::<Book>();
    let written = || books.query().filter(|b| b.authorship_book().exists());
    assert_eq!(titles(written()).await, ["Engines", "Notes"]);
    let authorships = pool.relations::<Authorship>();

    let deleted = authorships.soft_delete_at(&library.ada_engines.id, then());
    deleted.await.expect("soft-deleted");

    let unwritten = books.query().filter(|b| !b.authorship_book().exists());
    let read = (titles(written()).await, titles(unwritten).await);
    assert_eq!(read, (names(["Notes"]), names(["Engines"])));
}

pub async fn a_typed_query_does_not_traverse_to_a_soft_deleted_entity(pool: TypeqlPool) {
    library_without_ada(&pool).await;
    let books = pool.repository::<Book>();

    // Nor through any relation she plays in.
    let written = books.query().filter(|b| b.authorship_book().exists());
    let by_ada = books.query().filter(|b| {
        b.authorship_book()
            .any(|w| w.author().any(|a| a.name.eq("Ada")))
    });
    let shares = books
        .query()
        .with(|b| b.authorship_book())
        .aggregate(|(_, w)| w.share.sum());

    let read = (titles(written).await, titles(by_ada).await);
    assert_eq!(read, (names(["Notes"]), names([])));
    assert_eq!(shares.await.expect("summed"), 40, "Bob's share of Notes");
}

pub async fn a_typed_query_does_not_join_the_soft_deleted(pool: TypeqlPool) {
    let library = library(&pool).await;
    let authors = pool.repository::<Author>();
    let deleted = authors.soft_delete_at(&library.bob.id, then()).await;
    deleted.expect("soft-deleted");
    let authorships = pool.relations::<Authorship>();
    let deleted = authorships.soft_delete_at(&library.ada_notes.id, then());
    deleted.await.expect("soft-deleted");

    let joined = pool
        .repository::<Book>()
        .query()
        .with(|b| b.authorship_book())
        .with(|(_, w)| w.author())
        .all()
        .await
        .expect("queried");

    let expected = (library.engines, library.ada_engines, library.ada);
    assert_eq!(joined, [expected], "one live authorship of a live author");
}

pub async fn a_typed_query_reads_the_soft_deleted_when_asked(pool: TypeqlPool) {
    library_without_ada(&pool).await;
    let authors = pool.repository::<Author>();

    let with = authors.query().with_deleted();
    let count = with.count().await.expect("counted");
    let written = with.aggregate(|a| a.books.sum()).await.expect("summed");
    let from_repository = authors.with_deleted().query().count().await;
    let by_ada = pool
        .repository::<Book>()
        .query()
        .with_deleted()
        .filter(|b| {
            b.authorship_book()
                .any(|w| w.author().any(|a| a.name.eq("Ada")))
        });

    assert_eq!((count, written), (2, 3));
    assert_eq!(from_repository.expect("counted"), 2);
    assert_eq!(titles(by_ada).await, ["Engines", "Notes"]);
}

pub async fn a_typed_query_of_only_the_deleted_reads_what_they_lead_to_whole(pool: TypeqlPool) {
    let library = library_without_ada(&pool).await;
    let authors = pool.repository::<Author>();

    let only = authors.query().only_deleted();
    let all = only.all().await.expect("queried");
    // Her authorships are hidden from any other read.
    let hers = only.with(|a| a.authorship_author()).count().await;
    let bob = authors.query().only_deleted().filter(|a| a.name.eq("Bob"));
    let from_repository = authors.only_deleted().query().count().await;

    assert_eq!((all, hers.expect("counted")), (vec![library.ada], 2));
    assert_eq!(bob.count().await.expect("counted"), 0);
    assert_eq!(from_repository.expect("counted"), 1);
}

/// The one value of each row, in the order read.
fn firsts<T>(rows: Vec<(T,)>) -> Vec<T> {
    rows.into_iter().map(|(first,)| first).collect()
}

/// The names of `authors`, sorted.
fn sorted_names(authors: Vec<Author>) -> Vec<String> {
    let mut names: Vec<_> = authors.into_iter().map(|author| author.name).collect();
    names.sort();
    names
}

pub async fn a_written_query_that_asks_for_the_alive_reads_what_a_typed_query_reads(
    pool: TypeqlPool,
) {
    library_without_ada(&pool).await;
    let literal = typeql! { match $a isa {Author}, has {Author::name} $n; select $n; sort $n; };
    let alive = typeql! {
        match $a isa {Author}, has {Author::name} $n; {Author::alive($a)};
        select $n;
        sort $n;
    };
    assert_eq!(
        alive.to_typeql(),
        "match $a isa author, has author-name $n; not { $a has author-deleted-at $_; };\n\
         select $n;\n\
         sort $n;"
    );

    let every: Vec<(String,)> = pool.query(&literal).tuples().await.expect("read");
    let kept: Vec<(String,)> = pool.query(&alive).tuples().await.expect("read");
    let typed = pool.repository::<Author>().query().all().await;

    // What is written is what is asked: without the form, the deleted are matched.
    assert_eq!(firsts(every), names(["Ada", "Bob"]));
    assert_eq!(firsts(kept), sorted_names(typed.expect("queried")));
}

pub async fn a_written_query_that_asks_for_the_deleted_reads_what_only_deleted_reads(
    pool: TypeqlPool,
) {
    library_without_ada(&pool).await;
    let deleted = typeql! {
        match $a isa {Author}, has {Author::name} $n; {Author::deleted($a)};
        select $n;
    };
    assert_eq!(
        deleted.to_typeql(),
        "match $a isa author, has author-name $n; $a has author-deleted-at $_;\nselect $n;"
    );

    let found: Vec<(String,)> = pool.query(&deleted).tuples().await.expect("read");
    let authors = pool.repository::<Author>();
    let typed = authors.query().only_deleted().all().await;

    assert_eq!(firsts(found), names(["Ada"]));
    assert_eq!(names(["Ada"]), sorted_names(typed.expect("queried")));
}

pub async fn a_written_query_hides_a_subtype_by_the_marker_it_inherits(pool: TypeqlPool) {
    library(&pool).await;
    let essayists = pool.repository::<Essayist>();
    let (cy, di) = (author("Cy", 0), author("Di", 0));
    let (id, essays) = (cy.id, 7);
    let stored = [
        Essayist { author: cy, essays },
        Essayist { author: di, essays },
    ];
    essayists.insert_many(&stored).await.expect("stored");
    let deleted = essayists.soft_delete_at(&id, then()).await;
    assert!(deleted.expect("soft-deleted"));
    let alive = typeql! {
        match $e isa {Essayist}, has {Author::name} $n; {Essayist::alive($e)};
        select $n;
    };
    let gone = typeql! {
        match $e isa {Essayist}, has {Author::name} $n; {Essayist::deleted($e)};
        select $n;
    };
    assert_eq!(
        alive.to_typeql(),
        "match $e isa essayist, has author-name $n; not { $e has author-deleted-at $_; };\n\
         select $n;"
    );

    let kept: Vec<(String,)> = pool.query(&alive).tuples().await.expect("read");
    let marked: Vec<(String,)> = pool.query(&gone).tuples().await.expect("read");
    let typed = essayists.query().all().await.expect("queried");
    let typed_gone = essayists.query().only_deleted().all().await;

    let named = |essayists: Vec<Essayist>| -> Vec<String> {
        let authors = essayists.into_iter().map(|essayist| essayist.author);
        sorted_names(authors.collect())
    };
    assert_eq!(
        (firsts(kept), firsts(marked)),
        (names(["Di"]), names(["Cy"]))
    );
    assert_eq!(named(typed), names(["Di"]));
    assert_eq!(named(typed_gone.expect("queried")), names(["Cy"]));
}

/// The shares of the authorships the written queries of the alive and of the deleted read,
/// and those a typed query does of each.
async fn written_and_typed_shares(pool: &TypeqlPool) -> [Vec<i64>; 4] {
    let alive = typeql! {
        match $w isa {Authorship}, has {Authorship::share} $s; {Authorship::alive($w)};
        select $s;
        sort $s;
    };
    let deleted = typeql! {
        match $w isa {Authorship}, has {Authorship::share} $s; {Authorship::deleted($w)};
        select $s;
        sort $s;
    };
    let kept: Vec<(i64,)> = pool.query(&alive).tuples().await.expect("read");
    let marked: Vec<(i64,)> = pool.query(&deleted).tuples().await.expect("read");
    let authorships = pool.relations::<Authorship>();
    let typed = authorships.all().await.expect("read");
    let typed_marked = authorships.only_deleted().all().await.expect("read");
    [
        firsts(kept),
        shares(typed),
        firsts(marked),
        shares(typed_marked),
    ]
}

pub async fn a_written_query_hides_a_relation_by_its_marker_and_by_a_deleted_player(
    pool: TypeqlPool,
) {
    let library = library(&pool).await;
    let alive = typeql! { match $w isa {Authorship}; {Authorship::alive($w)}; select $w; };
    assert_eq!(
        alive.to_typeql(),
        "match $w isa authorship; not { $w has authorship-deleted-at $_; }; \
         not { $w links ($d_w); $d_w has author-deleted-at $_; }; select $w;"
    );
    let authorships = pool.relations::<Authorship>();
    let deleted = authorships.soft_delete_at(&library.bob_notes.id, then());
    assert!(deleted.await.expect("soft-deleted"));

    // Bob's authorship is deleted itself.
    let by_marker = written_and_typed_shares(&pool).await;
    assert_eq!(
        by_marker,
        [vec![60, 100], vec![60, 100], vec![40], vec![40]]
    );

    let authors = pool.repository::<Author>();
    let deleted = authors.soft_delete_at(&library.ada.id, then()).await;
    assert!(deleted.expect("soft-deleted"));

    // Ada's are hidden with her, and are not deleted themselves.
    let by_player = written_and_typed_shares(&pool).await;
    assert_eq!(by_player, [vec![], vec![], vec![40], vec![40]]);
}

pub async fn a_written_query_asks_for_the_alive_inside_a_not_and_an_or(pool: TypeqlPool) {
    library_without_ada(&pool).await;
    let unwritten = typeql! {
        match
            $b isa {Book}, has {Book::title} $t;
            not {
                $w isa {Authorship}, links ({Authorship::book}: $b);
                {Authorship::alive($w)};
            };
        select $t;
    };
    let either = typeql! {
        match
            $a isa {Author}, has {Author::name} $n;
            { {Author::deleted($a)}; } or { $a has {Author::books} == 1; {Author::alive($a)}; };
        select $n;
        sort $n;
    };

    let found: Vec<(String,)> = pool.query(&unwritten).tuples().await.expect("read");
    let both: Vec<(String,)> = pool.query(&either).tuples().await.expect("read");
    let books = pool.repository::<Book>();
    let typed = books.query().filter(|b| !b.authorship_book().exists());

    // Engines was written by Ada alone, whose authorship is hidden with her.
    assert_eq!(firsts(found), names(["Engines"]));
    assert_eq!(titles(typed).await, ["Engines"]);
    assert_eq!(firsts(both), names(["Ada", "Bob"]));
}

pub async fn a_function_asks_for_the_alive_as_a_written_query_does(pool: TypeqlPool) {
    let library = library(&pool).await;
    let authorships = pool.relations::<Authorship>();
    let deleted = authorships.soft_delete_at(&library.ada_notes.id, then());
    assert!(deleted.await.expect("soft-deleted"));

    let of_ada = kept_authorships(&pool, &library.ada).await.expect("called");
    let typed = authorships.of_player(|roles| roles.author, &library.ada.id);

    assert_eq!(of_ada, [library.ada_engines]);
    assert_eq!(of_ada, typed.await.expect("read"));
}
