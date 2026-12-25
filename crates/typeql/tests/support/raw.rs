//! What hand-written TypeQL owes on every TypeDB backend, as bodies that take a pool: a
//! `typeql!` query read into rows, tuples and documents, and functions called from Rust.
//!
//! Each body is handed a pool on an empty database of its own. A test binary supplies the
//! pool and lists the cases once, with [`raw_cases`].

use fundamental_core::Error as _;
use fundamental_macros::{Attribute, Entity, Relation};
use fundamental_typeql::{
    Query, Stream, TransactionKind, TypeqlError, TypeqlFunction, TypeqlPool, TypeqlRow, function,
    typeql,
};
use serde::Deserialize;

/// A public name, as an attribute type of its own.
#[derive(Attribute, Debug, Clone, PartialEq, Eq)]
pub struct Handle(pub String);

/// Someone who writes, joins teams and follows others.
#[derive(Entity, Debug, Clone, PartialEq, Eq)]
#[entity(plays(Membership::member, Follows::follower, Follows::followed))]
pub struct Author {
    #[entity(id)]
    pub id: String,
    pub name: String,
    pub age: Option<i64>,
    pub handle: Handle,
}

/// What authors are members of.
#[derive(Entity, Debug, Clone, PartialEq, Eq)]
#[entity(plays(Membership::group))]
pub struct Team {
    #[entity(id)]
    pub id: String,
    pub name: String,
}

/// One author's place in one team. The team's role is stored under another name.
#[derive(Relation, Debug, Clone, PartialEq, Eq)]
pub struct Membership {
    #[relation(role(Author))]
    pub member: String,
    #[relation(role(Team), name = "crew")]
    pub group: String,
    pub since: i64,
}

/// One author follows another.
#[derive(Relation, Debug, Clone, PartialEq, Eq)]
pub struct Follows {
    #[relation(role(Author))]
    pub follower: String,
    #[relation(role(Author))]
    pub followed: String,
}

/// Everyone in a team with `author`, and not `author`.
#[function]
fn teammates(author: &Author) -> Stream<Author> {
    typeql! {
        match
            $m isa {Membership}, links ({Membership::member}: $author, {Membership::group}: $t);
            $o isa {Membership}, links ({Membership::member}: $other, {Membership::group}: $t);
            not { $other is $author; };
        return { $other };
    }
}

/// How many members the team with the id `team` has.
#[function]
fn team_size(team: String) -> i64 {
    typeql! {
        match
            $t isa {Team}, has {Team::id} == $team;
            $m isa {Membership}, links ({Membership::group}: $t);
        return count;
    }
}

/// What [`team_size`] is rewritten to: the same name and signature, counting every author.
#[function(name = "team_size")]
fn team_size_rewritten(team: String) -> i64 {
    typeql! {
        match
            $t isa {Team}, has {Team::id} == $team;
            $a isa {Author};
        return count;
    }
}

/// Whether `author` is a member of any team.
#[function]
fn is_member(author: &Author) -> bool {
    typeql! {
        match $m isa {Membership}, links ({Membership::member}: $author);
        return check;
    }
}

/// The author known by `handle`.
#[function]
fn by_handle(handle: Handle) -> Option<Author> {
    typeql! {
        match $a isa {Author}, has $handle;
        return first $a;
    }
}

/// The handle and the age of the oldest author whose age is known.
#[function(name = "eldest")]
fn oldest() -> Option<(Handle, i64)> {
    typeql! {
        match $a isa {Author}, has {Handle} $h, has {Author::age} $g; let $years = $g + 0;
        sort $years desc;
        return first $h, $years;
    }
}

/// Each author's handle with the team they are in.
#[function]
fn placements() -> Stream<(Handle, Team)> {
    typeql! {
        match
            $a isa {Author}, has {Handle} $h;
            $m isa {Membership}, links ({Membership::member}: $a, {Membership::group}: $t);
        return { $h, $t };
    }
}

/// Everyone `from` follows, and everyone they follow, and so on.
#[function]
fn reachable(from: &Author) -> Stream<Author> {
    typeql! {
        match
            { $f isa {Follows}, links ({Follows::follower}: $from, {Follows::followed}: $x); }
            or {
                let $mid in {reachable}($from);
                $f isa {Follows}, links ({Follows::follower}: $mid, {Follows::followed}: $x);
            };
        return { $x };
    }
}

fn author(id: &str, age: Option<i64>) -> Author {
    let mut name = id.to_owned();
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Author {
        id: id.to_owned(),
        name,
        age,
        handle: Handle(format!("@{id}")),
    }
}

/// The models and the functions defined; Ada (36), Bob and Cy (17) stored; Ada and Bob in
/// the engine team since 1843 and 1850; Ada follows Bob, who follows Cy.
struct Cast {
    ada: Author,
    bob: Author,
    cy: Author,
    engine: Team,
}

async fn cast(pool: &TypeqlPool) -> Cast {
    pool.definition()
        .entity::<Author>()
        .entity::<Team>()
        .relation::<Membership>()
        .relation::<Follows>()
        .function::<teammates>()
        .function::<team_size>()
        .function::<is_member>()
        .function::<by_handle>()
        .function::<oldest>()
        .function::<placements>()
        .function::<reachable>()
        .define()
        .await
        .expect("the schema is defined");
    let cast = Cast {
        ada: author("ada", Some(36)),
        bob: author("bob", None),
        cy: author("cy", Some(17)),
        engine: Team {
            id: "engine".to_owned(),
            name: "Engine".to_owned(),
        },
    };
    pool.repository::<Author>()
        .insert_many(&[cast.ada.clone(), cast.bob.clone(), cast.cy.clone()])
        .await
        .expect("authors stored");
    pool.repository::<Team>()
        .insert(&cast.engine)
        .await
        .expect("the team stored");
    let memberships = pool.relations::<Membership>();
    for (member, since) in [(&cast.ada, 1843), (&cast.bob, 1850)] {
        let membership = Membership {
            member: member.id.clone(),
            group: cast.engine.id.clone(),
            since,
        };
        memberships.insert(&membership).await.expect("joined");
    }
    let follows = pool.relations::<Follows>();
    for (follower, followed) in [(&cast.ada, &cast.bob), (&cast.bob, &cast.cy)] {
        let follow = Follows {
            follower: follower.id.clone(),
            followed: followed.id.clone(),
        };
        follows.insert(&follow).await.expect("followed");
    }
    cast
}

/// The names of `authors`, sorted.
fn names(authors: &[Author]) -> Vec<&str> {
    let mut names: Vec<&str> = authors.iter().map(|author| author.name.as_str()).collect();
    names.sort_unstable();
    names
}

/// Lists every case once, as a test that runs it with the pool `$with_pool` hands it.
///
/// `$with_pool` is an `async fn(impl AsyncFnOnce(TypeqlPool))`: it gives the case a pool on
/// an empty database, and cleans up after it.
macro_rules! raw_cases {
    ($with_pool:path) => {
        $crate::support::raw::raw_cases! {
            @each $with_pool;
            a_written_query_reads_rows_of_models_and_values,
            a_written_query_reads_tuples_in_the_order_it_selects,
            a_variable_a_try_leaves_unbound_is_read_as_none,
            a_written_query_reads_a_relation_with_its_players,
            a_row_that_does_not_fit_its_type_names_the_variable,
            a_nested_fetch_is_read_into_documents,
            a_document_that_does_not_fit_its_type_names_the_path,
            a_written_write_is_committed_in_a_transaction_of_its_own,
            a_written_query_inside_a_transaction_sees_what_it_wrote,
            a_schema_query_and_text_that_is_no_query_are_refused_on_a_pool,
            a_written_value_is_bound_and_never_becomes_query_text,
            a_query_handed_over_as_a_string_binds_its_values_by_name,
            a_function_is_called_on_a_pool_and_in_a_transaction,
            a_function_answers_one_value_a_flag_or_nothing,
            a_function_takes_an_attribute_and_returns_several_values,
            a_function_is_called_inside_a_written_query,
            a_recursive_function_reaches_everything_it_leads_to,
            functions_defined_again_as_written_are_left_alone,
            a_function_whose_text_changed_is_redefined_by_defining_it_again,
            a_function_defined_twice_by_hand_is_refused_by_the_server,
        }
    };
    (@each $with_pool:path; $($case:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread")]
            async fn $case() {
                $with_pool($crate::support::raw::$case).await;
            }
        )*
    };
}
pub(crate) use raw_cases;

/// An author and their name.
#[derive(TypeqlRow, Debug, PartialEq)]
struct Named {
    a: Author,
    #[row(variable = "n")]
    name: String,
}

pub async fn a_written_query_reads_rows_of_models_and_values(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let least = 18_i64;
    let query = typeql! {
        match
            $a isa {Author}, has {Author::name} $n, has {Author::age} $g;
            $g >= {least};
        select $a, $n;
    };
    assert_eq!(
        query.to_typeql(),
        "given $bound_0: integer;\n\
         match\n\
         $a isa author, has author-name $n, has author-age $g;\n\
         $g >= $bound_0;\n\
         select $a, $n;"
    );

    let rows: Vec<Named> = pool.query(&query).rows().await.expect("read");

    assert_eq!(
        rows,
        [Named {
            a: cast.ada,
            name: "Ada".to_owned()
        }]
    );
}

pub async fn a_written_query_reads_tuples_in_the_order_it_selects(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let query = typeql! {
        match $a isa {Author}, has {Author::name} $n, has {Handle} $h;
        select $h, $a, $n;
        sort $n desc;
        limit 2;
    };

    let found: Vec<(Handle, Author, String)> = pool.query(&query).tuples().await.expect("read");

    assert_eq!(
        found,
        [
            (Handle("@cy".to_owned()), cast.cy, "Cy".to_owned()),
            (Handle("@bob".to_owned()), cast.bob, "Bob".to_owned()),
        ]
    );
    let counted = typeql! { match $a isa {Author}; reduce $c = count; };
    let count: Vec<(i64,)> = pool.query(&counted).tuples().await.expect("counted");
    assert_eq!(count, [(3,)]);
    let unordered = Query::new("match $a isa author;");
    let refused = pool
        .query(&unordered)
        .tuples::<(Author,), _>()
        .await
        .expect_err("no order to read a tuple in");
    assert_eq!(refused.error_code(), "TYPEQL_022", "{refused:?}");
}

/// An author with what a `try` may have found.
#[derive(TypeqlRow, Debug, PartialEq)]
struct Perhaps {
    n: String,
    g: Option<i64>,
    m: Option<Membership>,
}

pub async fn a_variable_a_try_leaves_unbound_is_read_as_none(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let query = typeql! {
        match
            $a isa {Author}, has {Author::name} $n;
            try { $a has {Author::age} $g; };
            try { $m isa {Membership}, links ({Membership::member}: $a); };
        select $n, $g, $m;
        sort $n;
    };

    let rows: Vec<Perhaps> = pool.query(&query).rows().await.expect("read");

    let membership = |member: &Author, since| Membership {
        member: member.id.clone(),
        group: cast.engine.id.clone(),
        since,
    };
    assert_eq!(
        rows,
        [
            Perhaps {
                n: "Ada".to_owned(),
                g: Some(36),
                m: Some(membership(&cast.ada, 1843))
            },
            Perhaps {
                n: "Bob".to_owned(),
                g: None,
                m: Some(membership(&cast.bob, 1850))
            },
            Perhaps {
                n: "Cy".to_owned(),
                g: Some(17),
                m: None
            },
        ]
    );
}

pub async fn a_written_query_reads_a_relation_with_its_players(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let query = typeql! {
        match
            $m isa {Membership}, links ({Membership::group}: $t), has {Membership::since} $s;
            $s < 1850;
        select $m, $t;
    };

    let found: Vec<(Membership, Team)> = pool.query(&query).tuples().await.expect("read");

    assert_eq!(
        found,
        [(
            Membership {
                member: cast.ada.id,
                group: cast.engine.id.clone(),
                since: 1843
            },
            cast.engine
        )]
    );
}

/// A row that reads a name as a number.
#[derive(TypeqlRow, Debug)]
struct Misread {
    #[expect(dead_code, reason = "only ever refused")]
    n: i64,
}

pub async fn a_row_that_does_not_fit_its_type_names_the_variable(pool: TypeqlPool) {
    cast(&pool).await;
    let query = typeql! { match $a isa {Author}, has {Author::name} $n; select $n; };

    let refused = pool
        .query(&query)
        .rows::<Misread>()
        .await
        .expect_err("a name is no number");

    assert_eq!(refused.error_code(), "TYPEQL_022", "{refused:?}");
    assert!(
        matches!(&refused, TypeqlError::Column { variable, .. } if variable == "n"),
        "{refused:?}"
    );
    let models = typeql! { match $a isa {Author}, has {Author::name} $n; select $n; };
    let refused = pool
        .query(&models)
        .tuples::<(Author,), _>()
        .await
        .expect_err("a name is no author");
    assert!(
        matches!(&refused, TypeqlError::Column { variable, .. } if variable == "n"),
        "{refused:?}"
    );
}

/// An author with the teams they are in, as a `fetch` shapes it.
#[derive(Deserialize, Debug, PartialEq)]
struct Profile {
    name: String,
    age: Option<i64>,
    teams: Vec<Joined>,
}

#[derive(Deserialize, Debug, PartialEq)]
struct Joined {
    team: String,
    since: i64,
}

pub async fn a_nested_fetch_is_read_into_documents(pool: TypeqlPool) {
    cast(&pool).await;
    let query = typeql! {
        match $a isa {Author}, has {Author::name} $n;
        sort $n;
        fetch {
            "name": $n,
            "age": $a.{Author::age},
            "teams": [
                match
                    $m isa {Membership}, links ({Membership::member}: $a, {Membership::group}: $t);
                    $m has {Membership::since} $s;
                    $t has {Team::name} $tn;
                fetch { "team": $tn, "since": $s };
            ],
        };
    };

    let profiles: Vec<Profile> = pool.query(&query).documents().await.expect("read");

    let engine = |since| Joined {
        team: "Engine".to_owned(),
        since,
    };
    assert_eq!(
        profiles,
        [
            Profile {
                name: "Ada".to_owned(),
                age: Some(36),
                teams: vec![engine(1843)]
            },
            Profile {
                name: "Bob".to_owned(),
                age: None,
                teams: vec![engine(1850)]
            },
            Profile {
                name: "Cy".to_owned(),
                age: Some(17),
                teams: Vec::new()
            },
        ]
    );
}

/// A profile whose teams are read as numbers.
#[derive(Deserialize, Debug)]
struct Misshapen {
    #[expect(dead_code, reason = "only ever refused")]
    teams: Vec<Counted>,
}

#[derive(Deserialize, Debug)]
struct Counted {
    #[expect(dead_code, reason = "only ever refused")]
    team: i64,
}

pub async fn a_document_that_does_not_fit_its_type_names_the_path(pool: TypeqlPool) {
    cast(&pool).await;
    let ada = "ada";
    let query = typeql! {
        match $a isa {Author}, has {Author::id} == {ada};
        fetch {
            "teams": [
                match
                    $m isa {Membership}, links ({Membership::member}: $a, {Membership::group}: $t);
                    $t has {Team::name} $tn;
                fetch { "team": $tn };
            ],
        };
    };

    let refused = pool
        .query(&query)
        .documents::<Misshapen>()
        .await
        .expect_err("a team's name is no number");

    assert_eq!(refused.error_code(), "TYPEQL_023", "{refused:?}");
    assert!(
        matches!(&refused, TypeqlError::Document { path, .. } if path == "teams[0].team"),
        "{refused:?}"
    );
}

pub async fn a_written_write_is_committed_in_a_transaction_of_its_own(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let authors = pool.repository::<Author>();
    let (bob, age) = (cast.bob.id.as_str(), 41_i64);

    let inserted = typeql! {
        match $a isa {Author}, has {Author::id} == {bob};
        insert $a has {Author::age} {age};
    };
    assert_eq!(
        inserted.to_typeql(),
        "given $bound_0: string, $bound_1: integer;\n\
         match $a isa author, has author-id == $bound_0;\n\
         insert $a has author-age == $bound_1;"
    );
    pool.query(&inserted).await.expect("inserted");
    let aged = authors.find(&cast.bob.id).await.expect("read");
    assert_eq!(aged.and_then(|author| author.age), Some(41));

    let updated = typeql! {
        match $a isa {Author}, has {Author::id} == {bob};
        update $a has {Author::age} {age + 1};
    };
    pool.query(&updated).await.expect("updated");
    let aged = authors.find(&cast.bob.id).await.expect("read");
    assert_eq!(aged.and_then(|author| author.age), Some(42));

    let dora = author("dora", None);
    authors.insert(&dora).await.expect("stored");
    let deleted = typeql! {
        match $a isa {Author}, has {Author::id} == {dora.id};
        delete $a;
    };
    pool.query(&deleted).await.expect("deleted");
    assert_eq!(authors.find(&dora.id).await.expect("read"), None);
    assert_eq!(authors.count().await.expect("counted"), 3);
}

pub async fn a_written_query_inside_a_transaction_sees_what_it_wrote(pool: TypeqlPool) {
    cast(&pool).await;
    let dora = author("dora", Some(70));
    let everyone = typeql! { match $a isa {Author}; select $a; };

    let tx = pool
        .begin(TransactionKind::Write)
        .await
        .expect("a transaction");
    tx.repository::<Author>()
        .insert(&dora)
        .await
        .expect("stored");
    let inside: Vec<(Author,)> = tx.query(&everyone).tuples().await.expect("read");
    tx.rollback().await.expect("rolled back");

    let inside: Vec<Author> = inside.into_iter().map(|(author,)| author).collect();
    assert_eq!(names(&inside), ["Ada", "Bob", "Cy", "Dora"]);
    let outside: Vec<(Author,)> = pool.query(&everyone).tuples().await.expect("read");
    assert_eq!(outside.len(), 3);
}

pub async fn a_schema_query_and_text_that_is_no_query_are_refused_on_a_pool(pool: TypeqlPool) {
    cast(&pool).await;

    let schema = Query::new("define entity intruder;");
    let refused = pool.query(&schema).await.expect_err("a schema query");
    assert_eq!(refused.error_code(), "TYPEQL_020", "{refused:?}");
    assert!(!refused.is_retryable());

    let nonsense = Query::new("match $a isa;");
    let refused = pool.query(&nonsense).await.expect_err("not TypeQL");
    assert_eq!(refused.error_code(), "TYPEQL_021", "{refused:?}");

    let written = pool.schema().await.expect("the schema");
    assert!(!written.contains("intruder"), "{written}");
}

/// Asserts that exactly one author is named `hostile`, found by a query that binds it.
async fn found_by_name(pool: &TypeqlPool, hostile: &str) {
    let query = typeql! {
        match $a isa {Author}, has {Author::name} $n; $n == {hostile};
        select $a;
    };
    assert!(!query.body().contains(hostile), "{}", query.body());
    let found: Vec<(Author,)> = pool.query(&query).tuples().await.expect("read");
    assert_eq!(found.len(), 1, "{hostile}");
    assert_eq!(found[0].0.name, hostile);
}

pub async fn a_written_value_is_bound_and_never_becomes_query_text(pool: TypeqlPool) {
    cast(&pool).await;
    let hostile = [
        "\"; match $x isa author; delete $x; #",
        "a 'quoted' $name\nwith {braces} and \\ a backslash",
    ];
    for (index, name) in hostile.into_iter().enumerate() {
        let mut stored = author(&format!("hostile{index}"), None);
        stored.name = name.to_owned();
        pool.repository::<Author>()
            .insert(&stored)
            .await
            .expect("stored");
        found_by_name(&pool, name).await;
    }
    let count = pool.repository::<Author>().count().await.expect("counted");
    assert_eq!(count, 5);
}

pub async fn a_query_handed_over_as_a_string_binds_its_values_by_name(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let part = "b";
    let query = typeql!(
        "match $a isa author, has handle $h; $h like '^@[a-z]+$'; $h contains $part; # one
         select $a;",
        part = part,
    );

    let found: Vec<(Author,)> = pool.query(&query).tuples().await.expect("read");

    assert_eq!(found, [(cast.bob,)]);
}

pub async fn a_function_is_called_on_a_pool_and_in_a_transaction(pool: TypeqlPool) {
    let cast = cast(&pool).await;

    let found = teammates(&pool, &cast.ada).await.expect("called");
    assert_eq!(found, std::slice::from_ref(&cast.bob));
    assert!(teammates(&pool, &cast.cy).await.expect("called").is_empty());

    let inside: Result<(Vec<Author>, i64), TypeqlError> = pool
        .transaction(async |tx| {
            let joined = Membership {
                member: "cy".to_owned(),
                group: "engine".to_owned(),
                since: 1900,
            };
            tx.relations::<Membership>().insert(&joined).await?;
            let found = teammates(tx, &cast.ada).await?;
            Ok((found, team_size(tx, "engine".to_owned()).await?))
        })
        .await;
    let inside = inside.expect("committed");
    assert_eq!(names(&inside.0), ["Bob", "Cy"]);
    assert_eq!(inside.1, 3);
}

pub async fn a_function_answers_one_value_a_flag_or_nothing(pool: TypeqlPool) {
    let cast = cast(&pool).await;

    assert_eq!(
        team_size(&pool, "engine".to_owned()).await.expect("called"),
        2
    );
    assert_eq!(
        team_size(&pool, "nowhere".to_owned())
            .await
            .expect("called"),
        0
    );
    assert!(is_member(&pool, &cast.ada).await.expect("called"));
    assert!(!is_member(&pool, &cast.cy).await.expect("called"));
    assert_eq!(
        oldest(&pool).await.expect("called"),
        Some((Handle("@ada".to_owned()), 36))
    );
}

pub async fn a_function_takes_an_attribute_and_returns_several_values(pool: TypeqlPool) {
    let cast = cast(&pool).await;

    let found = by_handle(&pool, Handle("@bob".to_owned()))
        .await
        .expect("called");
    assert_eq!(found, Some(cast.bob));
    let nobody = by_handle(&pool, Handle("@nobody".to_owned()))
        .await
        .expect("called");
    assert_eq!(nobody, None);

    let mut placed = placements(&pool).await.expect("called");
    placed.sort_by(|(left, _), (right, _)| left.0.cmp(&right.0));
    assert_eq!(
        placed,
        [
            (Handle("@ada".to_owned()), cast.engine.clone()),
            (Handle("@bob".to_owned()), cast.engine),
        ]
    );
}

pub async fn a_function_is_called_inside_a_written_query(pool: TypeqlPool) {
    let cast = cast(&pool).await;
    let ada = cast.ada.id.as_str();
    let query = typeql! {
        match
            $a isa {Author}, has {Author::id} == {ada};
            let $mate in {teammates}($a);
            let $size = {team_size}("engine");
        select $mate, $size;
    };
    assert_eq!(
        query.to_typeql(),
        "given $bound_0: string;\n\
         match\n\
         $a isa author, has author-id == $bound_0;\n\
         let $mate in teammates($a);\n\
         let $size = team_size(\"engine\");\n\
         select $mate, $size;"
    );

    let found: Vec<(Author, i64)> = pool.query(&query).tuples().await.expect("read");

    assert_eq!(found, [(cast.bob, 2)]);
}

pub async fn a_recursive_function_reaches_everything_it_leads_to(pool: TypeqlPool) {
    let cast = cast(&pool).await;

    let from_ada = reachable(&pool, &cast.ada).await.expect("called");
    assert_eq!(names(&from_ada), ["Bob", "Cy"]);
    let from_bob = reachable(&pool, &cast.bob).await.expect("called");
    assert_eq!(names(&from_bob), ["Cy"]);
    assert!(reachable(&pool, &cast.cy).await.expect("called").is_empty());
}

pub async fn functions_defined_again_as_written_are_left_alone(pool: TypeqlPool) {
    cast(&pool).await;
    let before = pool.schema().await.expect("the schema");

    pool.definition()
        .function::<team_size>()
        .function::<reachable>()
        .define()
        .await
        .expect("the functions alone, again");
    pool.definition()
        .entity::<Author>()
        .entity::<Team>()
        .relation::<Membership>()
        .relation::<Follows>()
        .function::<teammates>()
        .function::<team_size>()
        .define()
        .await
        .expect("with their models, again");

    assert_eq!(pool.schema().await.expect("the schema"), before);
    assert_eq!(
        team_size(&pool, "engine".to_owned()).await.expect("called"),
        2
    );
}

pub async fn a_function_whose_text_changed_is_redefined_by_defining_it_again(pool: TypeqlPool) {
    cast(&pool).await;

    pool.definition()
        .function::<team_size_rewritten>()
        .function::<is_member>()
        .define()
        .await
        .expect("redefined, beside one that did not change");

    assert_eq!(
        team_size(&pool, "engine".to_owned()).await.expect("called"),
        3,
        "the function now counts every author"
    );
    pool.definition()
        .function::<team_size>()
        .define()
        .await
        .expect("redefined back");
    assert_eq!(
        team_size(&pool, "engine".to_owned()).await.expect("called"),
        2
    );
}

pub async fn a_function_defined_twice_by_hand_is_refused_by_the_server(pool: TypeqlPool) {
    cast(&pool).await;
    let again = Query::new(format!("define {}", team_size::definition()));
    let tx = pool.begin(TransactionKind::Schema).await.expect("begun");

    let refused = tx.query(&again).await.expect_err("it exists");

    assert_eq!(refused.server_code(), Some("FUN5"), "{refused:?}");
    tx.rollback().await.expect("rolled back");
}
