//! Many questions answered in one read-only transaction on the SQL tuple store; needs Docker.
#![cfg(feature = "sql")]
#![allow(missing_docs, reason = "test binary")]

mod support;

use std::mem;
use std::sync::{Arc, Mutex};

use fundamental_authz::AuthzError;
use fundamental_authz::authorizer::{Authorizer, CheckManyResponse, NativeEngine, Questions};
use fundamental_authz::backend::SqlTupleStore;
use fundamental_authz::schema::{
    NamespaceIr, NamespaceName, RelatedType, RelationIr, RelationName, RewriteIr, SchemaIr,
};
use fundamental_authz::tuple::{
    CanonicalId, CaveatContext, DirectEdge, ObjectRef, RelationTuple, ScopedEval, SubjectRef,
    TupleStore,
};
use fundamental_authz::zookie::{BackendTag, Consistency, HybridTs, Zookie};
use fundamental_db::DatabaseMetrics;
use fundamental_sql::SqlMetrics;
use fundamental_test_containers::sql::SqlSchema;

// ── The schema: documents owned by users or by a group's members ─────────────────────────

fn nn(name: &str) -> NamespaceName {
    NamespaceName::new(name).expect("a valid namespace")
}
fn rn(name: &str) -> RelationName {
    RelationName::new(name).expect("a valid relation")
}
fn obj(namespace: &str, id: &str) -> ObjectRef {
    ObjectRef::new(nn(namespace), CanonicalId::new(id).expect("a valid id"))
}
fn user(id: &str) -> SubjectRef {
    SubjectRef::leaf(nn("user"), CanonicalId::new(id).expect("a valid id"))
}
fn members_of(group: &str) -> SubjectRef {
    SubjectRef::userset(
        nn("group"),
        CanonicalId::new(group).expect("a valid id"),
        rn("member"),
    )
}
fn tuple(object: ObjectRef, relation: &str, subject: SubjectRef) -> RelationTuple {
    RelationTuple::new(object, rn(relation), subject)
}

fn schema() -> Arc<SchemaIr> {
    let members = || {
        vec![
            RelatedType::leaf(nn("user")),
            RelatedType::userset(nn("group"), rn("member")),
        ]
    };
    let group = NamespaceIr::new(
        nn("group"),
        vec![RelationIr::direct(rn("member"), members())],
    );
    let document = NamespaceIr::new(
        nn("document"),
        vec![
            RelationIr::direct(rn("owner"), members()),
            RelationIr::new(
                rn("viewer"),
                RewriteIr::Union(vec![
                    RewriteIr::ComputedUserset {
                        relation: rn("owner"),
                    },
                    RewriteIr::This,
                ]),
                vec![RelatedType::leaf(nn("user"))],
            ),
        ],
    );
    Arc::new(
        SchemaIr::builder()
            .namespace_ir(NamespaceIr::new(nn("user"), vec![]))
            .namespace_ir(group)
            .namespace_ir(document)
            .build()
            .expect("a valid schema"),
    )
}

fn ask(questions: &[(ObjectRef, &str, SubjectRef)]) -> Questions {
    let mut asked = questions.iter().cloned();
    let (object, relation, subject) = asked.next().expect("at least one question");
    asked.fold(
        Questions::new(object, rn(relation), subject),
        |questions, (object, relation, subject)| questions.and(object, rn(relation), subject),
    )
}

/// Direct, derived and group-held grants, and a question for each kind, granted or not.
fn granted() -> Vec<RelationTuple> {
    vec![
        tuple(obj("document", "readme"), "owner", user("bob")),
        tuple(obj("document", "plan"), "owner", members_of("eng")),
        tuple(obj("document", "notes"), "viewer", user("carol")),
        tuple(obj("group", "eng"), "member", user("alice")),
    ]
}

fn questions() -> Questions {
    ask(&[
        (obj("document", "readme"), "owner", user("bob")),
        (obj("document", "readme"), "viewer", user("bob")),
        (obj("document", "readme"), "viewer", user("alice")),
        (obj("document", "plan"), "viewer", user("alice")),
        (obj("document", "plan"), "owner", user("bob")),
        (obj("document", "notes"), "viewer", user("carol")),
        (obj("document", "notes"), "owner", user("carol")),
        (obj("group", "eng"), "member", user("alice")),
    ])
}

// ── The stores ───────────────────────────────────────────────────────────────────────────

/// A tuple store over a test schema of its own, the pool's transactions counted by `metrics`,
/// and a second store on the same schema through a pool of its own: another connection.
struct Fixture {
    store: SqlTupleStore,
    metrics: Arc<SqlMetrics>,
    other_connection: SqlTupleStore,
    _schema: SqlSchema,
}

async fn fixture() -> Fixture {
    let schema = SqlSchema::mint().await.expect("a test schema");
    support::migrate_tuple_table(schema.pool()).await;
    let metrics = Arc::new(SqlMetrics::with_defaults());
    let counted = schema
        .pool()
        .clone()
        .with_metrics(Arc::clone(&metrics) as Arc<dyn DatabaseMetrics>);
    Fixture {
        store: SqlTupleStore::new(counted),
        metrics,
        other_connection: SqlTupleStore::new(schema.pool().clone()),
        _schema: schema,
    }
}

/// How many transactions the counted pool has begun and committed so far.
fn transactions(metrics: &SqlMetrics) -> (u64, u64) {
    let snapshot = metrics.snapshot();
    (
        snapshot.base.transactions_total,
        snapshot.base.transactions_committed,
    )
}

/// Every question asked alone, each a single check at least as fresh as `zookie`.
async fn one_by_one(
    authz: &NativeEngine<SqlTupleStore>,
    questions: &Questions,
    zookie: &Zookie,
) -> Vec<bool> {
    let mut answers = Vec::new();
    for (object, relation, subject) in questions.iter() {
        answers.push(
            Authorizer::check(
                authz,
                object.clone(),
                relation.clone(),
                subject.clone(),
                CaveatContext::new(),
                Consistency::AtLeastAsFresh(zookie.clone()),
            )
            .await
            .expect("a single check")
            .allowed,
        );
    }
    answers
}

async fn check_many(
    authz: &NativeEngine<impl TupleStore>,
    questions: Questions,
) -> CheckManyResponse {
    Authorizer::check_many(authz, questions, Consistency::default())
        .await
        .expect("answered")
}

// ── One transaction ──────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn many_questions_begin_exactly_one_transaction_on_the_pool() {
    let fixture = fixture().await;
    let authz = NativeEngine::new(fixture.store, schema());
    Authorizer::write(&authz, &granted())
        .await
        .expect("granted");
    let before = transactions(&fixture.metrics);

    let response = check_many(&authz, questions()).await;

    let (begun, committed) = transactions(&fixture.metrics);
    assert_eq!(response.answers.len(), questions().len());
    assert_eq!(
        begun - before.0,
        1,
        "{} questions began {} transactions",
        questions().len(),
        begun - before.0
    );
    assert_eq!(committed - before.1, 1, "the one transaction commits");
}

#[tokio::test]
async fn the_answers_equal_single_checks_at_the_calls_one_zookie() {
    let fixture = fixture().await;
    let authz = NativeEngine::new(fixture.store, schema());
    Authorizer::write(&authz, &granted())
        .await
        .expect("granted");

    let response = check_many(&authz, questions()).await;

    assert_eq!(response.evaluated_at.backend(), BackendTag::SqlDb);
    assert_eq!(
        response.answers,
        vec![true, true, false, true, false, true, false, true]
    );
    assert_eq!(
        one_by_one(&authz, &questions(), &response.evaluated_at).await,
        response.answers,
        "a single check pinned at least as fresh as the call sees the same state"
    );
}

// ── One read point ───────────────────────────────────────────────────────────────────────

/// The SQL store, with `meanwhile` committed through another connection just after the first
/// edge of an evaluation is read, once the read point is fixed.
struct CommitsMeanwhile {
    inner: SqlTupleStore,
    other_connection: SqlTupleStore,
    meanwhile: Mutex<Vec<RelationTuple>>,
}

impl TupleStore for CommitsMeanwhile {
    fn backend(&self) -> BackendTag {
        self.inner.backend()
    }

    type Scope = <SqlTupleStore as TupleStore>::Scope;

    async fn evaluate<'a, F, T>(
        &'a self,
        consistency: Consistency,
        body: F,
    ) -> Result<T, AuthzError>
    where
        F: Fn(Arc<Self::Scope>) -> ScopedEval<'a, T> + Send + Sync + 'a,
        T: Send + 'a,
    {
        self.inner.evaluate(consistency, body).await
    }

    async fn read_edge(
        &self,
        scope: &Self::Scope,
        object: &ObjectRef,
        relation: &RelationName,
        subject: &SubjectRef,
    ) -> Result<Option<DirectEdge>, AuthzError> {
        let edge = self
            .inner
            .read_edge(scope, object, relation, subject)
            .await?;
        let meanwhile = mem::take(&mut *self.meanwhile.lock().expect("not poisoned"));
        if !meanwhile.is_empty() {
            self.other_connection.write(&meanwhile).await?;
        }
        Ok(edge)
    }

    async fn read_usersets(
        &self,
        scope: &Self::Scope,
        object: &ObjectRef,
        relation: &RelationName,
        limit: usize,
    ) -> Result<Vec<RelationTuple>, AuthzError> {
        self.inner
            .read_usersets(scope, object, relation, limit)
            .await
    }

    async fn read_all(
        &self,
        scope: &Self::Scope,
        object: &ObjectRef,
        relation: &RelationName,
        limit: usize,
    ) -> Result<Vec<RelationTuple>, AuthzError> {
        self.inner.read_all(scope, object, relation, limit).await
    }

    async fn read_by_subject(
        &self,
        scope: &Self::Scope,
        subject: &SubjectRef,
        object_namespace: Option<&NamespaceName>,
        relation: Option<&RelationName>,
        limit: usize,
    ) -> Result<Vec<RelationTuple>, AuthzError> {
        self.inner
            .read_by_subject(scope, subject, object_namespace, relation, limit)
            .await
    }

    async fn write(&self, tuples: &[RelationTuple]) -> Result<HybridTs, AuthzError> {
        self.inner.write(tuples).await
    }

    async fn delete(&self, tuples: &[RelationTuple]) -> Result<HybridTs, AuthzError> {
        self.inner.delete(tuples).await
    }
}

#[tokio::test]
async fn a_tuple_committed_during_the_call_changes_every_answer_that_depends_on_it_or_none() {
    let fixture = fixture().await;
    let store = CommitsMeanwhile {
        inner: fixture.store,
        other_connection: fixture.other_connection,
        meanwhile: Mutex::new(vec![tuple(obj("group", "ops"), "member", user("dave"))]),
    };
    let authz = NativeEngine::new(store, schema());
    Authorizer::write(
        &authz,
        &[
            tuple(obj("document", "readme"), "owner", members_of("ops")),
            tuple(obj("document", "plan"), "owner", members_of("ops")),
        ],
    )
    .await
    .expect("granted");
    // Each depends on dave joining ops, which another connection commits after the first read.
    // The call answers from before the commit, or, when the engine restarts the read, from
    // after it; never from both.
    let dependent = ask(&[
        (obj("document", "readme"), "viewer", user("dave")),
        (obj("group", "ops"), "member", user("dave")),
        (obj("document", "plan"), "owner", user("dave")),
    ]);

    let during = check_many(&authz, dependent.clone()).await;
    let after = check_many(&authz, dependent).await;

    assert!(
        during.answers == vec![false; 3] || during.answers == vec![true; 3],
        "the call answered from two states: {:?}",
        during.answers
    );
    assert_eq!(
        after.answers,
        vec![true; 3],
        "the commit is seen by the next call"
    );
}
