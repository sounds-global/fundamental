//! The behaviour every TypeDB backend owes a relation repository, as bodies that take a pool.
//!
//! Each body is handed a pool on an empty database of its own. A test binary supplies the
//! pool and lists the cases once, with [`relation_cases`].

use std::collections::BTreeSet;

use fundamental_core::Error as _;
use fundamental_core::model::typeql::Value;
use fundamental_macros::{Attribute, Entity, Relation};
use fundamental_typeql::{Query, RelationPlayers, TransactionKind, TypeqlError, TypeqlPool};
use uuid::Uuid;

/// A rank, as an attribute type an entity and a relation both own.
#[derive(Attribute, Debug, Clone, PartialEq, Eq)]
pub struct Grade(pub String);

/// Someone who plays every role but the employer's.
#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(plays(
    Employment::employee,
    Employment::witnesses,
    Employment::referee,
    Marriage::spouses
))]
pub struct Worker {
    #[entity(id)]
    pub id: Uuid,
    pub name: String,
    pub grade: Option<Grade>,
}

/// The employer, found by a key that is text.
#[derive(Entity, Debug, Clone, PartialEq)]
#[entity(plays(Employment::employer))]
pub struct Firm {
    #[entity(id)]
    pub id: String,
    pub name: String,
}

/// A relation identified by its players, with a role of every shape.
#[derive(Relation, Debug, Clone, PartialEq)]
pub struct Employment {
    #[relation(role(Worker))]
    pub employee: Uuid,
    #[relation(role(Firm), name = "hirer")]
    pub employer: String,
    #[relation(role(Worker))]
    pub witnesses: BTreeSet<Uuid>,
    #[relation(role(Worker))]
    pub referee: Option<Uuid>,
    pub since: i64,
    pub grade: Grade,
    pub salary: Option<i64>,
    pub notes: BTreeSet<String>,
}

/// A relation identified by a key of its own.
#[derive(Relation, Debug, Clone, PartialEq)]
pub struct Marriage {
    #[relation(id)]
    pub id: Uuid,
    #[relation(role(Worker))]
    pub spouses: BTreeSet<Uuid>,
    pub licence: String,
}

/// The entities every case starts with.
pub struct Cast {
    pub ada: Worker,
    pub bob: Worker,
    pub cy: Worker,
    pub acme: Firm,
    pub initech: Firm,
}

fn worker(name: &str, grade: Option<&str>) -> Worker {
    Worker {
        id: Uuid::new_v4(),
        name: name.to_owned(),
        grade: grade.map(|grade| Grade(grade.to_owned())),
    }
}

fn firm(id: &str) -> Firm {
    Firm {
        id: id.to_owned(),
        name: id.to_uppercase(),
    }
}

/// Defines every model, and stores three workers and two firms.
async fn cast(pool: &TypeqlPool) -> Cast {
    pool.definition()
        .entity::<Worker>()
        .entity::<Firm>()
        .relation::<Employment>()
        .relation::<Marriage>()
        .define()
        .await
        .expect("the schema is defined");
    let cast = Cast {
        ada: worker("Ada", Some("senior")),
        bob: worker("Bob", None),
        cy: worker("Cy", Some("junior")),
        acme: firm("acme"),
        initech: firm("initech"),
    };
    let workers = [cast.ada.clone(), cast.bob.clone(), cast.cy.clone()];
    pool.repository::<Worker>()
        .insert_many(&workers)
        .await
        .expect("workers stored");
    pool.repository::<Firm>()
        .insert_many(&[cast.acme.clone(), cast.initech.clone()])
        .await
        .expect("firms stored");
    cast
}

/// An employment with nothing optional.
fn bare(employee: &Worker, employer: &Firm, since: i64) -> Employment {
    Employment {
        employee: employee.id,
        employer: employer.id.clone(),
        witnesses: BTreeSet::new(),
        referee: None,
        since,
        grade: Grade("junior".to_owned()),
        salary: None,
        notes: BTreeSet::new(),
    }
}

/// Ada's employment at Acme, with every kind of role and field filled in.
fn full(cast: &Cast) -> Employment {
    Employment {
        witnesses: BTreeSet::from([cast.bob.id, cast.cy.id]),
        referee: Some(cast.bob.id),
        grade: Grade("senior".to_owned()),
        salary: Some(100),
        notes: BTreeSet::from(["engines".to_owned(), "notes".to_owned()]),
        ..bare(&cast.ada, &cast.acme, 1843)
    }
}

fn marriage(spouses: &[&Worker], licence: &str) -> Marriage {
    Marriage {
        id: Uuid::new_v4(),
        spouses: spouses.iter().map(|spouse| spouse.id).collect(),
        licence: licence.to_owned(),
    }
}

/// `employments` in the order of their years, which every case keeps distinct.
fn by_year(mut employments: Vec<Employment>) -> Vec<Employment> {
    employments.sort_by_key(|employment| employment.since);
    employments
}

/// How many times a case has the engine plan one read anew. With the `select` that TypeDB
/// 3.15.0 panicked on, some three runs in four of this many met a plan that did.
const PLANS: usize = 48;

/// Lists every case once, as a test that runs it with the pool `$with_pool` hands it.
///
/// `$with_pool` is an `async fn(impl AsyncFnOnce(TypeqlPool))`: it gives the case a pool on
/// an empty database, and cleans up after it.
macro_rules! relation_cases {
    ($with_pool:path) => {
        $crate::support::relations::relation_cases! {
            @each $with_pool;
            a_relation_round_trips_with_players_and_values_of_every_shape,
            a_relation_is_read_after_the_engine_has_counted_what_is_stored,
            a_typed_query_over_a_role_of_several_players_is_read_under_fresh_plans,
            a_relation_with_nothing_optional_round_trips,
            a_missing_relation_is_none,
            a_relation_whose_player_is_not_stored_is_refused_naming_the_role,
            a_relation_with_no_player_is_refused,
            a_keyed_relation_is_found_by_its_key,
            a_keyed_relation_is_deleted_by_its_key_and_its_players_stay,
            a_taken_relation_key_is_a_unique_violation,
            a_keyless_relation_is_identified_by_all_its_players,
            the_same_players_twice_is_a_duplicate_relation,
            relations_are_listed_by_one_player,
            an_update_replaces_what_a_keyless_relation_owns,
            an_update_of_a_keyed_relation_replaces_its_players_too,
            an_update_naming_a_player_that_is_not_stored_changes_nothing,
            updating_a_relation_that_is_not_stored_is_not_found,
            all_and_count_see_every_relation,
            a_role_with_too_few_players_is_refused_at_commit_as_a_cardinality,
            deleting_an_entity_takes_it_out_of_the_roles_it_plays,
            a_relation_left_with_no_player_disappears_at_commit,
            deleting_the_one_player_of_a_required_role_is_refused_at_commit,
            relation_values_are_bound_and_never_become_query_text,
            a_rolled_back_transaction_leaves_no_relation,
            a_transaction_stores_a_relation_with_the_players_it_wrote,
            defining_the_models_together_twice_changes_nothing,
            an_entity_is_defined_alone_before_the_relations_whose_roles_it_plays,
        }
    };
    (@each $with_pool:path; $($case:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread")]
            async fn $case() {
                $with_pool($crate::support::relations::$case).await;
            }
        )*
    };
}
pub(crate) use relation_cases;

pub async fn a_relation_round_trips_with_players_and_values_of_every_shape(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    let employment = full(&cast);

    employments.insert(&employment).await.expect("stored");

    let players = RelationPlayers::of(&employment);
    assert_eq!(
        employments.find_by_players(&players).await.expect("read"),
        Some(employment.clone())
    );
    assert_eq!(employments.all().await.expect("read"), [employment]);
    assert_eq!(
        pool.repository::<Worker>()
            .find(&cast.ada.id)
            .await
            .expect("read"),
        Some(cast.ada),
        "a player owns the attribute type the relation owns too, and keeps its own value"
    );
}

/// TypeDB plans a read by how much is stored, and counts that a moment after a commit, or at
/// a schema commit. Each round stores more, has it counted and the read planned anew: among
/// the plans of TypeDB 3.15.0 are those under which this read panicked while a `select` stood
/// between its two `match`es (typedb issue 8128).
pub async fn a_relation_is_read_after_the_engine_has_counted_what_is_stored(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();

    for round in 0..PLANS {
        let employment = hired(&pool, &cast, round).await;

        let players = RelationPlayers::of(&employment);
        assert_eq!(
            employments.find_by_players(&players).await.expect("read"),
            Some(employment),
            "round {round}"
        );
    }
}

/// Stores three new workers and a new firm, and the employment of the first at the firm since
/// `round`, witnessed by the two others, one of them its referee. Then the schema is
/// committed again, at which TypeDB counts what is stored.
async fn hired(pool: &TypeqlPool, cast: &Cast, round: usize) -> Employment {
    let employments = pool.relations::<Employment>();
    {
        let [employee, witness, referee] = [
            worker("Dee", None),
            worker("Eve", None),
            worker("Fay", None),
        ];
        let firm = firm(&format!("firm-{round}"));
        pool.repository::<Worker>()
            .insert_many(&[employee.clone(), witness.clone(), referee.clone()])
            .await
            .expect("workers stored");
        pool.repository::<Firm>()
            .insert(&firm)
            .await
            .expect("firm stored");
        let employment = Employment {
            employee: employee.id,
            employer: firm.id.clone(),
            witnesses: BTreeSet::from([witness.id, referee.id]),
            referee: Some(referee.id),
            since: i64::try_from(round).expect("a small round"),
            ..full(cast)
        };
        employments.insert(&employment).await.expect("stored");
        pool.definition()
            .relation::<Employment>()
            .define()
            .await
            .expect("defined again");
        employment
    }
}

/// A typed query's conditions and its reads branch: an `or` over a relation, a `distinct`
/// before the read, a part for each role. TypeDB 3.15.0 panics on a branch that joins, under
/// some plans (typedb issue 8128), and a role of several players is what repeats there. What
/// a typed query lowers to is held to answer under every plan.
pub async fn a_typed_query_over_a_role_of_several_players_is_read_under_fresh_plans(
    pool: TypeqlPool,
) {
    let cast = cast(&pool).await;
    let workers = pool.repository::<Worker>();
    let firms = pool.repository::<Firm>();

    for round in 0..PLANS {
        let employment = hired(&pool, &cast, round).await;
        let latest = employment.since;

        let witnesses = workers.query().filter(|w| {
            w.name.eq("nobody") | w.employment_witnesses().any(|e| e.since.gte(latest))
        });
        let found = witnesses.all().await.expect("queried");
        assert_eq!(found.len(), 2, "round {round}");
        assert_eq!(
            witnesses.count().await.expect("counted"),
            2,
            "round {round}"
        );

        let witnessed = firms.query().filter(|f| {
            f.name.eq("nobody")
                | f.employment_employer()
                    .any(|e| e.witnesses().any(|w| w.name.starts_with("E")))
        });
        let found = witnessed.all().await.expect("queried");
        assert_eq!(found.len(), round + 1, "round {round}");
    }
}

pub async fn a_relation_with_nothing_optional_round_trips(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    let employment = bare(&cast.bob, &cast.initech, 1900);

    employments.insert(&employment).await.expect("stored");

    let players = RelationPlayers::<Employment>::new()
        .player(|roles| roles.employee, &cast.bob.id)
        .player(|roles| roles.employer, &cast.initech.id);
    assert_eq!(
        employments.find_by_players(&players).await.expect("read"),
        Some(employment)
    );
}

pub async fn a_missing_relation_is_none(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    let marriages = pool.relations::<Marriage>();
    let players = RelationPlayers::of(&bare(&cast.ada, &cast.acme, 1843));

    assert_eq!(
        employments.find_by_players(&players).await.expect("read"),
        None
    );
    assert!(
        !employments
            .delete_by_players(&players)
            .await
            .expect("asked")
    );
    assert_eq!(marriages.find(&Uuid::new_v4()).await.expect("read"), None);
    assert!(!marriages.exists(&Uuid::new_v4()).await.expect("asked"));
    assert!(!marriages.delete(&Uuid::new_v4()).await.expect("asked"));
    assert_eq!(employments.all().await.expect("read"), []);
}

pub async fn a_relation_whose_player_is_not_stored_is_refused_naming_the_role(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    let nowhere = bare(&cast.ada, &firm("nowhere"), 1843);
    let mut unwitnessed = bare(&cast.ada, &cast.acme, 1844);
    unwitnessed.witnesses = BTreeSet::from([cast.bob.id, Uuid::new_v4()]);

    let refused = employments.insert(&nowhere).await.expect_err("no firm");
    assert!(
        matches!(
            refused,
            TypeqlError::PlayerNotFound {
                relation: "employment",
                role: "hirer"
            }
        ),
        "{refused:?}"
    );
    assert_eq!(refused.error_code(), "TYPEQL_017");
    assert_eq!(refused.http_status_code(), 404);
    let refused = employments
        .insert(&unwitnessed)
        .await
        .expect_err("no witness");
    assert!(
        matches!(
            refused,
            TypeqlError::PlayerNotFound {
                role: "witnesses",
                ..
            }
        ),
        "{refused:?}"
    );
    assert_eq!(employments.count().await.expect("counted"), 0);
}

pub async fn a_relation_with_no_player_is_refused(pool: TypeqlPool) {
    cast(&pool).await;
    let marriages = pool.relations::<Marriage>();

    let refused = marriages
        .insert(&marriage(&[], "L-0"))
        .await
        .expect_err("nobody");

    assert!(
        matches!(
            refused,
            TypeqlError::NoPlayers {
                relation: "marriage"
            }
        ),
        "{refused:?}"
    );
    assert_eq!(refused.http_status_code(), 400);
    assert_eq!(marriages.count().await.expect("counted"), 0);
}

pub async fn a_keyed_relation_is_found_by_its_key(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let marriages = pool.relations::<Marriage>();
    let first = marriage(&[&cast.ada, &cast.bob], "L-1");
    let again = marriage(&[&cast.ada, &cast.bob], "L-2");

    marriages
        .insert_many(&[first.clone(), again.clone()])
        .await
        .expect("the same players twice, each under its own key");

    assert_eq!(
        marriages.find(&first.id).await.expect("read"),
        Some(first.clone())
    );
    assert_eq!(
        marriages.find(&again.id).await.expect("read"),
        Some(again.clone())
    );
    assert!(marriages.exists(&first.id).await.expect("asked"));
}

pub async fn a_keyed_relation_is_deleted_by_its_key_and_its_players_stay(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let marriages = pool.relations::<Marriage>();
    let first = marriage(&[&cast.ada, &cast.bob], "L-1");
    let again = marriage(&[&cast.ada, &cast.bob], "L-2");
    marriages
        .insert_many(&[first.clone(), again.clone()])
        .await
        .expect("stored");

    assert!(marriages.delete(&first.id).await.expect("deleted"));
    assert!(!marriages.delete(&first.id).await.expect("asked"));
    assert!(marriages.remove(&again).await.expect("removed"));
    assert_eq!(marriages.count().await.expect("counted"), 0);
    assert_eq!(
        pool.repository::<Worker>().count().await.expect("counted"),
        3,
        "the players stay"
    );
}

pub async fn a_taken_relation_key_is_a_unique_violation(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let marriages = pool.relations::<Marriage>();
    let first = marriage(&[&cast.ada, &cast.bob], "L-1");
    marriages.insert(&first).await.expect("stored");
    let mut taken = marriage(&[&cast.cy], "L-2");
    taken.id = first.id;

    let refused = marriages
        .insert(&taken)
        .await
        .expect_err("the key is taken");

    assert!(
        matches!(refused, TypeqlError::UniqueViolation { .. }),
        "{refused:?}"
    );
    assert_eq!(marriages.all().await.expect("read"), [first]);
}

pub async fn a_keyless_relation_is_identified_by_all_its_players(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    let alone = bare(&cast.ada, &cast.acme, 1843);
    let mut witnessed = bare(&cast.ada, &cast.acme, 1850);
    witnessed.witnesses = BTreeSet::from([cast.bob.id]);
    employments
        .insert_many(&[alone.clone(), witnessed.clone()])
        .await
        .expect("one more player is another relation");
    let two = RelationPlayers::<Employment>::new()
        .player(|roles| roles.employee, &cast.ada.id)
        .player(|roles| roles.employer, &cast.acme.id);
    let three = two.clone().player(|roles| roles.witnesses, &cast.bob.id);

    assert_eq!(
        employments.find_by_players(&two).await.expect("read"),
        Some(alone)
    );
    assert_eq!(
        employments.find_by_players(&three).await.expect("read"),
        Some(witnessed.clone())
    );
    assert!(employments.delete_by_players(&two).await.expect("deleted"));
    assert_eq!(
        employments.all().await.expect("read"),
        [witnessed.clone()],
        "only the relation with exactly those players went"
    );
    assert!(employments.remove(&witnessed).await.expect("removed"));
    assert!(!employments.remove(&witnessed).await.expect("asked"));
}

pub async fn the_same_players_twice_is_a_duplicate_relation(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    let first = full(&cast);
    employments.insert(&first).await.expect("stored");
    let mut again = first.clone();
    again.since = 1900;

    let refused = employments
        .insert(&again)
        .await
        .expect_err("stored already");

    assert!(
        matches!(
            refused,
            TypeqlError::DuplicateRelation {
                relation: "employment"
            }
        ),
        "{refused:?}"
    );
    assert_eq!(refused.http_status_code(), 409);
    assert_eq!(employments.all().await.expect("read"), [first]);
}

pub async fn relations_are_listed_by_one_player(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    let ada_at_acme = bare(&cast.ada, &cast.acme, 1843);
    let bob_at_acme = bare(&cast.bob, &cast.acme, 1850);
    let mut ada_at_initech = bare(&cast.ada, &cast.initech, 1860);
    ada_at_initech.witnesses = BTreeSet::from([cast.bob.id]);
    employments
        .insert_many(&[
            ada_at_acme.clone(),
            bob_at_acme.clone(),
            ada_at_initech.clone(),
        ])
        .await
        .expect("stored");

    let of_ada = employments
        .of_player(|roles| roles.employee, &cast.ada.id)
        .await;
    assert_eq!(
        by_year(of_ada.expect("read")),
        [ada_at_acme.clone(), ada_at_initech.clone()]
    );
    let at_acme = employments
        .of_player(|roles| roles.employer, &cast.acme.id)
        .await;
    assert_eq!(by_year(at_acme.expect("read")), [ada_at_acme, bob_at_acme]);
    let at_initech = employments
        .of_player(|roles| roles.employer, &cast.initech.id)
        .await;
    assert_eq!(at_initech.expect("read"), [ada_at_initech.clone()]);
    let witnessed = employments
        .of_player(|roles| roles.witnesses, &cast.bob.id)
        .await;
    assert_eq!(
        witnessed.expect("read"),
        [ada_at_initech],
        "every player is read, not only the one asked about"
    );
    let of_nobody = employments
        .of_player(|roles| roles.employee, &Uuid::new_v4())
        .await;
    assert_eq!(of_nobody.expect("read"), []);
}

pub async fn an_update_replaces_what_a_keyless_relation_owns(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    let bystander = bare(&cast.bob, &cast.acme, 1850);
    let mut employment = full(&cast);
    employments
        .insert_many(&[employment.clone(), bystander.clone()])
        .await
        .expect("stored");
    employment.since = 1844;
    employment.grade = Grade("principal".to_owned());
    employment.salary = None;
    employment.notes = BTreeSet::from(["difference engine".to_owned()]);

    employments.update(&employment).await.expect("updated");

    assert_eq!(
        by_year(employments.all().await.expect("read")),
        [employment, bystander]
    );
}

pub async fn an_update_of_a_keyed_relation_replaces_its_players_too(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let marriages = pool.relations::<Marriage>();
    let bystander = marriage(&[&cast.ada, &cast.bob], "L-0");
    let mut wed = marriage(&[&cast.ada, &cast.bob], "L-1");
    marriages
        .insert_many(&[wed.clone(), bystander.clone()])
        .await
        .expect("stored");
    wed.spouses = BTreeSet::from([cast.bob.id, cast.cy.id]);
    wed.licence = "L-1b".to_owned();

    marriages.update(&wed).await.expect("updated");

    assert_eq!(marriages.find(&wed.id).await.expect("read"), Some(wed));
    assert_eq!(
        marriages.find(&bystander.id).await.expect("read"),
        Some(bystander)
    );
}

pub async fn an_update_naming_a_player_that_is_not_stored_changes_nothing(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let marriages = pool.relations::<Marriage>();
    let wed = marriage(&[&cast.ada, &cast.bob], "L-1");
    marriages.insert(&wed).await.expect("stored");
    let mut changed = wed.clone();
    changed.spouses = BTreeSet::from([cast.ada.id, Uuid::new_v4()]);
    changed.licence = "L-2".to_owned();

    let refused = marriages.update(&changed).await.expect_err("no spouse");

    assert!(
        matches!(
            refused,
            TypeqlError::PlayerNotFound {
                relation: "marriage",
                role: "spouses"
            }
        ),
        "{refused:?}"
    );
    assert_eq!(marriages.find(&wed.id).await.expect("read"), Some(wed));
}

pub async fn updating_a_relation_that_is_not_stored_is_not_found(pool: TypeqlPool) {
    let cast = cast(&pool).await;

    let keyless = pool
        .relations::<Employment>()
        .update(&bare(&cast.ada, &cast.acme, 1843))
        .await;
    let keyed = pool
        .relations::<Marriage>()
        .update(&marriage(&[&cast.ada], "L-1"))
        .await;

    for refused in [
        keyless.expect_err("not stored"),
        keyed.expect_err("not stored"),
    ] {
        assert!(
            matches!(refused, TypeqlError::NotFound { .. }),
            "{refused:?}"
        );
        assert_eq!(refused.http_status_code(), 404);
    }
}

pub async fn all_and_count_see_every_relation(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    assert_eq!(employments.count().await.expect("counted"), 0);
    let stored = [
        full(&cast),
        bare(&cast.bob, &cast.acme, 1850),
        bare(&cast.cy, &cast.initech, 1860),
    ];

    employments.insert_many(&stored).await.expect("stored");
    pool.relations::<Marriage>()
        .insert(&marriage(&[&cast.ada], "L-1"))
        .await
        .expect("a relation of another type");

    assert_eq!(employments.count().await.expect("counted"), 3);
    assert_eq!(by_year(employments.all().await.expect("read")), stored);
}

pub async fn a_role_with_too_few_players_is_refused_at_commit_as_a_cardinality(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let tx = pool.begin(TransactionKind::Write).await.expect("begun");
    let no_employer = Query::new(
        "match $p isa worker, has worker-id == $id; \
         insert $r isa employment, links (employee: $p), has employment-since == $since, \
         has grade == $grade;",
    )
    .bind("id", Value::String(cast.ada.id.to_string()))
    .bind("since", Value::Integer(1843))
    .bind("grade", Value::String("junior".to_owned()));
    let written = tx
        .query(&no_employer)
        .await
        .expect("counted only at commit");
    assert_eq!(written.into_rows().len(), 1);

    let refused = tx
        .commit()
        .await
        .expect_err("an employment has an employer");

    assert!(
        matches!(refused, TypeqlError::Cardinality { .. }),
        "{refused:?}"
    );
    assert_eq!(
        pool.relations::<Employment>()
            .count()
            .await
            .expect("counted"),
        0
    );
}

pub async fn deleting_an_entity_takes_it_out_of_the_roles_it_plays(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    let employment = full(&cast);
    employments.insert(&employment).await.expect("stored");

    let deleted = pool.repository::<Worker>().delete(&cast.bob.id).await;

    assert!(deleted.expect("an optional player may go"));
    let mut without_bob = employment.clone();
    without_bob.witnesses = BTreeSet::from([cast.cy.id]);
    without_bob.referee = None;
    assert_eq!(employments.all().await.expect("read"), [without_bob]);
    let before = RelationPlayers::of(&employment);
    assert_eq!(
        employments.find_by_players(&before).await.expect("read"),
        None,
        "its players are its identity, and they changed"
    );
}

pub async fn a_relation_left_with_no_player_disappears_at_commit(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let marriages = pool.relations::<Marriage>();
    let alone = marriage(&[&cast.ada], "L-1");
    marriages.insert(&alone).await.expect("stored");

    let deleted = pool.repository::<Worker>().delete(&cast.ada.id).await;

    assert!(deleted.expect("the one player may go"));
    assert_eq!(marriages.find(&alone.id).await.expect("read"), None);
    assert_eq!(marriages.count().await.expect("counted"), 0);
}

pub async fn deleting_the_one_player_of_a_required_role_is_refused_at_commit(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    let workers = pool.repository::<Worker>();
    let employment = bare(&cast.ada, &cast.acme, 1843);
    employments.insert(&employment).await.expect("stored");

    let refused = workers
        .delete(&cast.ada.id)
        .await
        .expect_err("an employment has an employee");

    assert!(
        matches!(refused, TypeqlError::Cardinality { .. }),
        "{refused:?}"
    );
    assert!(workers.exists(&cast.ada.id).await.expect("asked"));
    assert_eq!(employments.all().await.expect("read"), [employment]);
}

pub async fn relation_values_are_bound_and_never_become_query_text(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    let hostile = "it's \"quoted\"; $r isa employment; delete $r;\nline two \\ and a tab\t.";
    let trap = firm(hostile);
    pool.repository::<Firm>()
        .insert(&trap)
        .await
        .expect("stored");
    let bystander = bare(&cast.bob, &cast.acme, 1850);
    let mut employment = bare(&cast.ada, &trap, 1843);
    employment.notes = BTreeSet::from(["\"".to_owned(), "$note".to_owned(), hostile.to_owned()]);
    employment.grade = Grade("'; match $r isa employment; delete $r; '".to_owned());

    employments
        .insert_many(&[employment.clone(), bystander.clone()])
        .await
        .expect("stored as written");

    let at_trap = employments
        .of_player(|roles| roles.employer, &trap.id)
        .await;
    assert_eq!(at_trap.expect("read"), [employment.clone()]);
    employment.notes = BTreeSet::from([format!("{hostile}{hostile}")]);
    employments
        .update(&employment)
        .await
        .expect("updated as written");
    let players = RelationPlayers::of(&employment);
    assert_eq!(
        employments.find_by_players(&players).await.expect("read"),
        Some(employment)
    );
    assert!(
        employments
            .delete_by_players(&players)
            .await
            .expect("deleted")
    );
    assert_eq!(employments.all().await.expect("read"), [bystander]);
}

pub async fn a_rolled_back_transaction_leaves_no_relation(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employment = full(&cast);
    let players = RelationPlayers::of(&employment);
    let tx = pool.begin(TransactionKind::Write).await.expect("begun");
    let within = tx.relations::<Employment>();
    within.insert(&employment).await.expect("written");
    assert_eq!(
        within.find_by_players(&players).await.expect("read"),
        Some(employment.clone()),
        "a transaction reads its own writes"
    );
    assert_eq!(
        pool.relations::<Employment>()
            .find_by_players(&players)
            .await
            .expect("read"),
        None,
        "nobody else does before it commits"
    );

    tx.rollback().await.expect("rolled back");

    assert_eq!(
        pool.relations::<Employment>()
            .count()
            .await
            .expect("counted"),
        0
    );
}

pub async fn a_transaction_stores_a_relation_with_the_players_it_wrote(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let dee = worker("Dee", None);
    let employment = bare(&dee, &cast.acme, 1870);

    let counted = pool
        .transaction(async |tx| {
            tx.repository::<Worker>().insert(&dee).await?;
            let employments = tx.relations::<Employment>();
            employments.insert(&employment).await?;
            employments.count().await
        })
        .await;

    assert_eq!(counted.expect("committed"), 1);
    let of_dee = pool
        .relations::<Employment>()
        .of_player(|roles| roles.employee, &dee.id)
        .await;
    assert_eq!(of_dee.expect("read"), [employment]);
}

pub async fn defining_the_models_together_twice_changes_nothing(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let employments = pool.relations::<Employment>();
    let employment = full(&cast);
    employments.insert(&employment).await.expect("stored");

    pool.definition()
        .relation::<Marriage>()
        .entity::<Firm>()
        .relation::<Employment>()
        .entity::<Worker>()
        .define()
        .await
        .expect("defined again, listed in another order");

    assert_eq!(employments.all().await.expect("read"), [employment]);
}

pub async fn an_entity_is_defined_alone_before_the_relations_whose_roles_it_plays(
    pool: TypeqlPool,
) {
    pool.define::<Firm>()
        .await
        .expect("the role it plays is declared with it");
    pool.define::<Worker>().await.expect("defined");
    pool.define::<Worker>().await.expect("defined again");
    let stubbed = pool.schema().await.expect("the schema");
    assert!(stubbed.contains("plays employment:hirer"), "{stubbed}");
    assert!(!stubbed.contains("employment-since"), "{stubbed}");

    pool.define_relation::<Employment>()
        .await
        .expect("the relation's own definition completes it");
    pool.define_relation::<Marriage>().await.expect("defined");
    pool.define::<Firm>().await.expect("defined after it too");
    let whole = pool.schema().await.expect("the schema");
    let missing: Vec<&str> = [
        "relates employee @card(1..1)",
        "relates hirer @card(1..1)",
        "relates witnesses @card(0..)",
        "owns employment-since @card(1..1)",
    ]
    .into_iter()
    .filter(|declared| !whole.contains(declared))
    .collect();
    assert!(missing.is_empty(), "{missing:?} missing from {whole}");
    an_employment_is_stored(&pool).await;
}

/// Stores a worker, a firm and the employment between them, and reads it back.
async fn an_employment_is_stored(pool: &TypeqlPool) {
    let ada = worker("Ada", None);
    let acme = firm("acme");
    pool.repository::<Worker>()
        .insert(&ada)
        .await
        .expect("stored");
    pool.repository::<Firm>()
        .insert(&acme)
        .await
        .expect("stored");
    let employment = bare(&ada, &acme, 1843);
    let employments = pool.relations::<Employment>();
    employments.insert(&employment).await.expect("stored");
    assert_eq!(employments.all().await.expect("read"), [employment]);
}
