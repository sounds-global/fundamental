// The tour the guide (`fundamental_typeql::guide`) follows, one function a page: each takes a
// pool on a database that holds the domain's schema and what the functions before it stored.

use std::collections::BTreeSet;
use std::time::Duration;

use fundamental_typeql::{
    BeginOptions, RelationPlayers, TransactionKind, TypeqlError, TypeqlPool, TypeqlResult,
    TypeqlRow, typeql,
};
use serde::Deserialize;

use crate::domain::{
    AnyCompany, Company, CompanyId, Contract, Email, Employment, Person, PersonId, Startup,
    colleagues, head_count,
};

/// A person with nothing optional but an age.
fn person(id: &str, name: &str, age: Option<i64>) -> Person {
    Person {
        id: PersonId(id.to_owned()),
        name: name.to_owned(),
        email: Email(format!("{id}@example.com")),
        nickname: None,
        skills: BTreeSet::new(),
        age,
    }
}

fn company(id: &str, name: &str) -> Company {
    Company {
        id: CompanyId(id.to_owned()),
        name: name.to_owned(),
        email: None,
    }
}

fn employment(employee: &str, employer: &str, since: i64) -> Employment {
    Employment {
        employee: PersonId(employee.to_owned()),
        employer: CompanyId(employer.to_owned()),
        since,
        title: None,
    }
}

/// The names of `people`, in the order they were answered.
fn names(people: &[Person]) -> Vec<&str> {
    people.iter().map(|person| person.name.as_str()).collect()
}

/// Runs every page of the guide, in order.
///
/// # Errors
/// The first refusal of the database.
pub async fn tour(pool: &TypeqlPool) -> TypeqlResult<()> {
    store_entities(pool).await?;
    store_relations(pool).await?;
    transact(pool).await?;
    ask(pool).await?;
    reduce(pool).await?;
    write_typeql(pool).await?;
    call_functions(pool).await
}

/// Repositories: entities stored, read, changed and removed by their id.
async fn store_entities(pool: &TypeqlPool) -> TypeqlResult<()> {
    let people = pool.repository::<Person>();
    let mut ada = person("ada", "Ada", Some(36));
    ada.skills = BTreeSet::from(["engines".to_owned(), "notes".to_owned()]);

    people.insert(&ada).await?;
    people
        .insert_many(&[person("bob", "Bob", Some(17)), person("cy", "Cy", None)])
        .await?;
    assert_eq!(people.find(&ada.id).await?, Some(ada.clone()));
    assert!(people.exists(&PersonId("bob".to_owned())).await?);
    assert_eq!(people.count().await?, 3);

    // An update replaces what the entity owns: the nickname is added, nothing else changes.
    ada.nickname = Some("the countess".to_owned());
    people.update(&ada).await?;
    assert_eq!(people.find(&ada.id).await?, Some(ada));

    refuse_and_delete(pool).await?;
    store_companies(pool).await
}

/// What the database refuses, and a delete that says whether anything was there.
async fn refuse_and_delete(pool: &TypeqlPool) -> TypeqlResult<()> {
    let people = pool.repository::<Person>();

    // A taken id is refused by the statement that writes it, and nothing is stored.
    let twin = people.insert(&person("ada", "Twin", None)).await;
    assert!(matches!(twin, Err(TypeqlError::UniqueViolation { .. })));
    // So is a value outside its range.
    let ancient = people.insert(&person("old", "Old", Some(200))).await;
    assert!(matches!(ancient, Err(TypeqlError::ValueConstraint { .. })));

    let dee = person("dee", "Dee", None);
    people.insert(&dee).await?;
    assert!(people.delete(&dee.id).await?);
    assert!(!people.delete(&dee.id).await?, "nobody left to delete");
    Ok(())
}

/// A subtype is stored through a repository of its own, under the id it inherits.
async fn store_companies(pool: &TypeqlPool) -> TypeqlResult<()> {
    pool.repository::<Company>()
        .insert(&company("acme", "Acme"))
        .await?;
    let startups = pool.repository::<Startup>();
    let bolt = Startup {
        company: company("bolt", "Bolt"),
        founded: 2021,
    };
    startups.insert(&bolt).await?;
    assert_eq!(startups.find(&bolt.company.id).await?, Some(bolt));
    Ok(())
}

/// Relation repositories: a relation identified by its players, and one with a key.
async fn store_relations(pool: &TypeqlPool) -> TypeqlResult<()> {
    let employments = pool.relations::<Employment>();
    let ada_at_acme = Employment {
        title: Some("Engineer".to_owned()),
        ..employment("ada", "acme", 2019)
    };
    employments.insert(&ada_at_acme).await?;
    employments
        .insert_many(&[
            employment("ada", "bolt", 2021),
            employment("bob", "acme", 2022),
        ])
        .await?;

    // Without a key, the players are the identity: the same players twice is a duplicate.
    let again = employments.insert(&employment("ada", "acme", 2020)).await;
    assert!(matches!(again, Err(TypeqlError::DuplicateRelation { .. })));
    // A player that is not stored is refused, naming the role.
    let nowhere = employments
        .insert(&employment("ada", "nowhere", 2024))
        .await;
    let refused_role = match nowhere {
        Err(TypeqlError::PlayerNotFound { role, .. }) => Some(role),
        _ => None,
    };
    assert_eq!(refused_role, Some("employer"));

    address_by_players(pool, ada_at_acme).await?;
    sign_contracts(pool).await
}

/// A relation with no key is found, listed and updated by its players.
async fn address_by_players(pool: &TypeqlPool, ada_at_acme: Employment) -> TypeqlResult<()> {
    let (ada, acme) = (PersonId("ada".to_owned()), CompanyId("acme".to_owned()));
    let employments = pool.relations::<Employment>();

    // A role is named by its field, and takes an id of that field's type.
    let players = RelationPlayers::<Employment>::new()
        .player(|roles| roles.employee, &ada)
        .player(|roles| roles.employer, &acme);
    assert_eq!(
        employments.find_by_players(&players).await?,
        Some(ada_at_acme.clone())
    );
    let of_ada = employments.of_player(|roles| roles.employee, &ada).await?;
    assert_eq!(of_ada.len(), 2);

    let promoted = Employment {
        title: Some("Principal".to_owned()),
        ..ada_at_acme
    };
    employments.update(&promoted).await?;
    let stored = employments
        .find_by_players(&RelationPlayers::of(&promoted))
        .await?;
    assert_eq!(stored, Some(promoted));
    Ok(())
}

/// With a key, a relation is found and deleted by it, and several may share their players.
async fn sign_contracts(pool: &TypeqlPool) -> TypeqlResult<()> {
    let contracts = pool.relations::<Contract>();
    let contract = Contract {
        number: "C-1".to_owned(),
        employee: PersonId("ada".to_owned()),
        employer: CompanyId("acme".to_owned()),
        witnesses: BTreeSet::from([PersonId("bob".to_owned())]),
        salary: 100,
    };
    let renewal = Contract {
        number: "C-2".to_owned(),
        salary: 120,
        ..contract.clone()
    };
    contracts
        .insert_many(&[contract.clone(), renewal.clone()])
        .await?;
    assert_eq!(contracts.find(&contract.number).await?, Some(contract));
    assert!(contracts.delete(&renewal.number).await?);
    assert_eq!(contracts.count().await?, 1);
    Ok(())
}

/// Transactions: several writes, all or none, run again on a conflict.
async fn transact(pool: &TypeqlPool) -> TypeqlResult<()> {
    let dora = person("dora", "Dora", Some(41));
    let employed = pool
        .transaction(async |tx| {
            tx.repository::<Person>().insert(&dora).await?;
            let employments = tx.relations::<Employment>();
            employments
                .insert(&employment("dora", "acme", 2024))
                .await?;
            employments.count().await
        })
        .await?;
    assert_eq!(employed, 4);

    // A transaction begun by hand is the caller's to end, and reads its own writes.
    let quick = BeginOptions::new().timeout(Duration::from_secs(5));
    let tx = pool
        .begin_with_options(TransactionKind::Write, &quick)
        .await?;
    let eve = person("eve", "Eve", None);
    tx.repository::<Person>().insert(&eve).await?;
    assert!(tx.repository::<Person>().exists(&eve.id).await?);
    tx.rollback().await?;
    assert!(!pool.repository::<Person>().exists(&eve.id).await?);
    Ok(())
}

/// Typed queries: filters, traversals, joins, sorting and paging.
async fn ask(pool: &TypeqlPool) -> TypeqlResult<()> {
    let people = pool.repository::<Person>();

    let adults = people
        .query()
        .filter(|p| p.age.gte(18) & !p.name.starts_with("D"))
        .filter(|p| p.nickname.is_some() | p.skills.contains("notes"))
        .sort_by(|p| p.name.asc())
        .all()
        .await?;
    assert_eq!(names(&adults), ["Ada"]);
    // A shared attribute and a typed id compare as the value they wrap, or as themselves.
    let by_address = people
        .query()
        .filter(|p| p.email.eq("bob@example.com") | p.id.eq(PersonId("cy".to_owned())))
        .sort_by(|p| p.name.desc())
        .first()
        .await?;
    assert_eq!(by_address.map(|person| person.name).as_deref(), Some("Cy"));

    // A traversal follows a role the entity plays: to its employments, then to their employer.
    let recent_at_acme = people
        .query()
        .filter(|p| {
            p.employments()
                .any(|e| e.since.gte(2020) & e.employer().any(|c| c.name.eq("Acme")))
        })
        .sort_by(|p| p.name.asc())
        .all()
        .await?;
    assert_eq!(names(&recent_at_acme), ["Bob", "Dora"]);
    let unemployed = people
        .query()
        .filter(|p| !p.employments().exists())
        .all()
        .await?;
    assert_eq!(names(&unemployed), ["Cy"]);

    // A join answers a tuple: each person with each employment and its employer.
    let at_bolt: Vec<(Person, Employment, Company)> = people
        .query()
        .with(|p| p.employments())
        .with(|(_, employment)| employment.employer())
        .filter(|(_, _, company)| company.name.eq("Bolt"))
        .sort_by(|(_, employment, _)| employment.since.desc())
        .all()
        .await?;
    assert_eq!(at_bolt.len(), 1);
    assert_eq!(at_bolt[0].1.since, 2021);

    // A query on a supertype answers its subtypes too, each read as its exact type.
    let companies: Vec<AnyCompany> = pool
        .repository::<Company>()
        .query()
        .sort_by(|c| c.name.asc())
        .all_as()
        .await?;
    assert!(matches!(
        companies.as_slice(),
        [AnyCompany::Company(_), AnyCompany::Startup(_)]
    ));
    Ok(())
}

/// Typed queries: counts, reductions and groups.
async fn reduce(pool: &TypeqlPool) -> TypeqlResult<()> {
    let people = pool.repository::<Person>();
    let everyone = people.query();

    assert_eq!(everyone.count().await?, 4);
    assert_eq!(everyone.aggregate(|p| p.age.max()).await?, Some(41));
    let mean = everyone.aggregate(|p| p.age.mean()).await?;
    assert!(mean.is_some_and(|mean| (mean - 31.33).abs() < 0.01));

    let employed = people.query().with(|p| p.employments());
    let first_year = employed.aggregate(|(_, e)| e.since.min()).await?;
    assert_eq!(first_year, Some(2019));
    let twice_employed = employed
        .group_by(|(p, _)| &p.name)
        .count()
        .having(|employments| employments.gte(2))
        .all()
        .await?;
    assert_eq!(twice_employed, [("Ada".to_owned(), 2)]);

    // The latest hire of each company, by its name. A start-up is a company.
    let latest = pool
        .repository::<Company>()
        .query()
        .with(|c| c.employment_employer())
        .group_by(|(c, _)| &c.name)
        .aggregate(|(_, e)| e.since.max())
        .all()
        .await?;
    let expected = [("Acme", Some(2024)), ("Bolt", Some(2021))];
    assert_eq!(latest, expected.map(|(name, year)| (name.to_owned(), year)));
    Ok(())
}

/// A person with one of their employments, as a `typeql!` query selects them.
#[derive(TypeqlRow, Debug, PartialEq)]
struct Employed {
    p: Person,
    since: i64,
    title: Option<String>,
}

/// A person with their employments, as a `fetch` shapes them.
#[derive(Deserialize, Debug, PartialEq)]
struct Profile {
    name: String,
    age: Option<i64>,
    jobs: Vec<Job>,
}

#[derive(Deserialize, Debug, PartialEq)]
struct Job {
    company: String,
    since: i64,
}

/// Hand-written TypeQL: rows, tuples, a nested fetch and a write.
async fn write_typeql(pool: &TypeqlPool) -> TypeqlResult<()> {
    let from = 2020_i64;
    let query = typeql! {
        match
            $p isa {Person};
            $e isa {Employment}, links ({Employment::employee}: $p), has {Employment::since} $since;
            $since >= {from};
            try { $e has {Employment::title} $title; };
        select $p, $since, $title;
        sort $since;
    };
    let rows: Vec<Employed> = pool.query(&query).rows().await?;
    let years: Vec<i64> = rows.iter().map(|row| row.since).collect();
    assert_eq!(years, [2021, 2022, 2024]);
    assert!(rows.iter().all(|row| row.title.is_none()));

    let query = typeql! {
        match $p isa {Person}, has {Person::name} $n, has {Email} $mail;
        select $n, $mail;
        sort $n;
        limit 2;
    };
    let named: Vec<(String, Email)> = pool.query(&query).tuples().await?;
    assert_eq!(named[1].1, Email("bob@example.com".to_owned()));

    let query = typeql! {
        match $p isa {Person}, has {Person::name} $n;
        sort $n;
        fetch {
            "name": $n,
            "age": $p.{Person::age},
            "jobs": [
                match
                    $e isa {Employment}, links ({Employment::employee}: $p, {Employment::employer}: $c);
                    $e has {Employment::since} $s;
                    $c has {Company::name} $cn;
                sort $s;
                fetch { "company": $cn, "since": $s };
            ],
        };
    };
    let profiles: Vec<Profile> = pool.query(&query).documents().await?;
    assert_eq!(profiles.len(), 4);
    assert_eq!(profiles[0].jobs.len(), 2);
    assert_eq!(profiles[2].jobs, []);

    // A query that writes runs in a write transaction of its own, committed.
    let (who, age) = ("cy", 29_i64);
    let aged = typeql! {
        match $p isa {Person}, has {Person::id} == {who};
        insert $p has {Person::age} {age};
    };
    pool.query(&aged).await?;
    let people = pool.repository::<Person>();
    let cy = people.find(&PersonId(who.to_owned())).await?;
    assert_eq!(cy.and_then(|cy| cy.age), Some(29));
    Ok(())
}

/// Functions: called from Rust, on a pool or in a transaction, and inside a query.
async fn call_functions(pool: &TypeqlPool) -> TypeqlResult<()> {
    let ada = person("ada", "Ada", Some(36));
    let acme = company("acme", "Acme");

    let mates = colleagues(pool, &ada).await?;
    let mut mates = names(&mates);
    mates.sort_unstable();
    assert_eq!(mates, ["Bob", "Dora"]);
    assert_eq!(head_count(pool, &acme).await?, 3);

    let counted = pool
        .transaction(async |tx| {
            tx.relations::<Employment>()
                .insert(&employment("cy", "acme", 2025))
                .await?;
            head_count(tx, &acme).await
        })
        .await?;
    assert_eq!(counted, 4);

    let who = "bob";
    let query = typeql! {
        match
            $p isa {Person}, has {Person::id} == {who};
            let $mate in {colleagues}($p);
            $mate has {Person::name} $n;
        select $n;
        sort $n;
    };
    let found: Vec<(String,)> = pool.query(&query).tuples().await?;
    let found: Vec<&str> = found.iter().map(|(name,)| name.as_str()).collect();
    assert_eq!(found, ["Ada", "Cy", "Dora"]);
    Ok(())
}
