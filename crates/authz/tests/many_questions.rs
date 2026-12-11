//! Many questions answered in one read scope, over the in-memory relation-tuple store.
#![cfg(feature = "sql-memory")]
#![allow(missing_docs, reason = "test binary")]

mod many_questions_cases;

use std::collections::BTreeMap;
use std::mem;
use std::sync::{Arc, Mutex};

use fundamental_authz::AuthzError;
use fundamental_authz::authorizer::{
    Authorizer, AuthorizerExt, DynAuthorizer, HasAuthorizer, NativeEngine, Questions,
};
use fundamental_authz::backend::MemoryTupleStore;
use fundamental_authz::engine::{Engine, EvalLimits, TransitiveClosureIndex};
use fundamental_authz::schema::{
    CaveatIr, CaveatName, CaveatOperand, CaveatValue, CompareOp, NamespaceExt, NamespaceIr,
    NamespaceName, RelatedType, RelationIr, RelationName, RewriteIr, SchemaIr,
};
use fundamental_authz::tuple::{
    CanonicalId, Caveat, CaveatContext, DirectEdge, ObjectRef, RelationTuple, ScopedEval,
    SubjectRef, TupleStore, WallTime,
};
use fundamental_authz::zookie::{BackendTag, Consistency, HybridClock, HybridTs};
use fundamental_core::Error as _;
use fundamental_macros::Namespace;
use fundamental_sql_memory::MemoryDatabase;
<<<<<<< HEAD
use many_questions_cases::{Spans, ask, members_of, nn, obj, rn, tuple, user};
||||||| 3bc8e844
use tracing::Subscriber;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
=======
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
>>>>>>> origin/main
use tracing::subscriber::set_default;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::{Layer, SubscriberExt};
use tracing_subscriber::registry::Registry;

// ── The store: the memory store, with every read it serves recorded ───────────────────────

/// The memory store, recording each read it serves, and failing the n-th one when told to.
#[derive(Clone)]
struct RecordingStore {
    inner: MemoryTupleStore,
    reads: Arc<Mutex<Vec<String>>>,
    fail_at: Option<usize>,
    /// The consistency of every read scope opened, in order.
    scopes: Arc<Mutex<Vec<Consistency>>>,
    /// Tuples another writer commits while the next edge is read.
    meanwhile: Arc<Mutex<Vec<RelationTuple>>>,
    /// How many writes and deletes this store was asked for.
    writes: Arc<Mutex<usize>>,
}

impl RecordingStore {
    fn new() -> Self {
        Self {
            inner: MemoryTupleStore::new(MemoryDatabase::new()),
            reads: Arc::new(Mutex::new(Vec::new())),
            fail_at: None,
            scopes: Arc::new(Mutex::new(Vec::new())),
            meanwhile: Arc::new(Mutex::new(Vec::new())),
            writes: Arc::new(Mutex::new(0)),
        }
    }

    fn failing_at(read: usize) -> Self {
        Self {
            fail_at: Some(read),
            ..Self::new()
        }
    }

    /// Has another writer commit `tuples` while the next edge is read.
    fn write_meanwhile(&self, tuples: &[RelationTuple]) {
        self.meanwhile
            .lock()
            .expect("not poisoned")
            .extend_from_slice(tuples);
    }

    /// The consistency of every read scope this store opened, in order.
    fn scopes(&self) -> Vec<Consistency> {
        self.scopes.lock().expect("not poisoned").clone()
    }

    fn reads(&self) -> Vec<String> {
        self.reads.lock().expect("not poisoned").clone()
    }

    /// How many writes and deletes this store was asked for.
    fn writes(&self) -> usize {
        *self.writes.lock().expect("not poisoned")
    }

    fn count_write(&self) {
        *self.writes.lock().expect("not poisoned") += 1;
    }

    /// Records one read, and fails it when it is the one this store was told to fail.
    fn record(&self, read: String) -> Result<(), AuthzError> {
        let mut reads = self.reads.lock().expect("not poisoned");
        reads.push(read);
        if self.fail_at == Some(reads.len()) {
            return Err(AuthzError::StorageDecode("the store failed".to_string()));
        }
        Ok(())
    }
}

impl TupleStore for RecordingStore {
    fn backend(&self) -> BackendTag {
        self.inner.backend()
    }

    type Scope = <MemoryTupleStore as TupleStore>::Scope;

    async fn evaluate<'a, F, T>(
        &'a self,
        consistency: Consistency,
        body: F,
    ) -> Result<T, AuthzError>
    where
        F: Fn(Arc<Self::Scope>) -> ScopedEval<'a, T> + Send + Sync + 'a,
        T: Send + 'a,
    {
        self.scopes
            .lock()
            .expect("not poisoned")
            .push(consistency.clone());
        self.inner.evaluate(consistency, body).await
    }

    async fn read_edge(
        &self,
        scope: &Self::Scope,
        object: &ObjectRef,
        relation: &RelationName,
        subject: &SubjectRef,
    ) -> Result<Option<DirectEdge>, AuthzError> {
        self.record(format!("edge {object}#{relation}@{subject}"))?;
        let meanwhile = mem::take(&mut *self.meanwhile.lock().expect("not poisoned"));
        if !meanwhile.is_empty() {
            self.inner.write(&meanwhile).await?;
        }
        self.inner.read_edge(scope, object, relation, subject).await
    }

    async fn read_usersets(
        &self,
        scope: &Self::Scope,
        object: &ObjectRef,
        relation: &RelationName,
        limit: usize,
    ) -> Result<Vec<RelationTuple>, AuthzError> {
        self.record(format!("usersets {object}#{relation}"))?;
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
        self.record(format!("all {object}#{relation}"))?;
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
        self.record(format!("by subject {subject}"))?;
        self.inner
            .read_by_subject(scope, subject, object_namespace, relation, limit)
            .await
    }

    async fn write(&self, tuples: &[RelationTuple]) -> Result<HybridTs, AuthzError> {
        self.count_write();
        self.inner.write(tuples).await
    }

    async fn delete(&self, tuples: &[RelationTuple]) -> Result<HybridTs, AuthzError> {
        self.count_write();
        self.inner.delete(tuples).await
    }
}

// ── The schema: documents in folders, groups, and a team of roles and capabilities ───────

fn computed(relation: &str) -> RewriteIr {
    RewriteIr::ComputedUserset {
        relation: rn(relation),
    }
}

/// The six roles a team stores.
const ROLES: [&str; 6] = [
    "chair",
    "treasurer",
    "secretary",
    "member",
    "auditor",
    "guest",
];

/// 25 capabilities of a team, each held through two different roles of its six.
fn capabilities() -> Vec<(String, [&'static str; 2])> {
    (0..25)
        .map(|n| {
            let first = n % ROLES.len();
            let second = (first + 1 + (n / ROLES.len()) % (ROLES.len() - 1)) % ROLES.len();
            (format!("cap_{n:02}"), [ROLES[first], ROLES[second]])
        })
        .collect()
}

/// A team: six stored roles and 25 capabilities derived from them.
fn team() -> NamespaceIr {
    let mut relations: Vec<RelationIr> = ROLES
        .iter()
        .map(|role| RelationIr::direct(rn(role), vec![RelatedType::leaf(nn("user"))]))
        .collect();
    for (capability, [first, second]) in capabilities() {
        relations.push(RelationIr::new(
            rn(&capability),
            RewriteIr::Union(vec![computed(first), computed(second)]),
            vec![],
        ));
    }
    NamespaceIr::new(nn("team"), relations)
}

/// A document's owner, editor, parent folder, banned and viewer, with an `on_duty` window.
fn document() -> NamespaceIr {
    let on_duty = CaveatIr::And(vec![
        CaveatIr::Compare {
            left: CaveatOperand::Param("now".into()),
            op: CompareOp::Gte,
            right: CaveatOperand::Param("from".into()),
        },
        CaveatIr::Compare {
            left: CaveatOperand::Param("now".into()),
            op: CompareOp::Lt,
            right: CaveatOperand::Param("until".into()),
        },
    ]);
    NamespaceIr::new(
        nn("document"),
        vec![
            RelationIr::direct(
                rn("owner"),
                vec![
                    RelatedType::leaf(nn("user")),
                    RelatedType::userset(nn("group"), rn("member")),
                ],
            ),
            RelationIr::new(
                rn("editor"),
                RewriteIr::Union(vec![computed("owner"), RewriteIr::This]),
                vec![RelatedType::leaf(nn("user"))],
            ),
            RelationIr::direct(rn("parent"), vec![RelatedType::leaf(nn("folder"))]),
            RelationIr::direct(rn("banned"), vec![RelatedType::leaf(nn("user"))]),
            RelationIr::new(
                rn("viewer"),
                RewriteIr::Exclusion {
                    include: Box::new(RewriteIr::Union(vec![
                        computed("editor"),
                        RewriteIr::TupleToUserset {
                            tupleset: rn("parent"),
                            computed: rn("viewer"),
                        },
                        RewriteIr::This,
                    ])),
                    exclude: Box::new(computed("banned")),
                },
                vec![RelatedType::leaf(nn("user"))],
            ),
        ],
    )
    .with_caveats(BTreeMap::from([(
        CaveatName::new("on_duty").expect("a valid caveat"),
        on_duty,
    )]))
}

fn schema() -> Arc<SchemaIr> {
    let group = NamespaceIr::new(
        nn("group"),
        vec![RelationIr::direct(
            rn("member"),
            vec![
                RelatedType::leaf(nn("user")),
                RelatedType::userset(nn("group"), rn("member")),
            ],
        )],
    );
    let folder = NamespaceIr::new(
        nn("folder"),
        vec![RelationIr::direct(
            rn("viewer"),
            vec![
                RelatedType::leaf(nn("user")),
                RelatedType::userset(nn("group"), rn("member")),
            ],
        )],
    );
    Arc::new(
        SchemaIr::builder()
            .namespace_ir(NamespaceIr::new(nn("user"), vec![]))
            .namespace_ir(group)
            .namespace_ir(folder)
            .namespace_ir(document())
            .namespace_ir(team())
            .build()
            .expect("a valid schema"),
    )
}

// ── Asking ───────────────────────────────────────────────────────────────────────────────

async fn engine_limited(
    store: RecordingStore,
    tuples: &[RelationTuple],
    limits: EvalLimits,
) -> Engine<RecordingStore> {
    if !tuples.is_empty() {
        store.write(tuples).await.expect("written");
    }
    Engine::with_limits(store, schema(), limits)
}

async fn engine_with(store: RecordingStore, tuples: &[RelationTuple]) -> Engine<RecordingStore> {
    engine_limited(store, tuples, EvalLimits::default()).await
}

async fn engine(tuples: &[RelationTuple]) -> Engine<RecordingStore> {
    engine_with(RecordingStore::new(), tuples).await
}

/// Every question answered together, inside one read scope.
async fn answers<S: TupleStore>(
    engine: &Engine<S>,
    questions: &Questions,
) -> Result<Vec<bool>, AuthzError> {
    engine
        .store()
        .evaluate(Consistency::default(), |scope| {
            Box::pin(async move { engine.check_many_in(questions, &scope).await })
        })
        .await
}

/// Every question asked alone, each in a read scope of its own over the same tuples.
async fn one_by_one<S: TupleStore>(
    engine: &Engine<S>,
    questions: &Questions,
) -> Result<Vec<bool>, AuthzError> {
    let mut answers = Vec::new();
    for (object, relation, subject) in questions.iter() {
        answers.push(
            engine
                .check(
                    object.clone(),
                    relation.clone(),
                    subject.clone(),
                    CaveatContext::new(),
                    Consistency::default(),
                )
                .await?,
        );
    }
    Ok(answers)
}

// ── The questions type ───────────────────────────────────────────────────────────────────

#[derive(Namespace)]
enum User {}

#[derive(Namespace)]
enum Folder {
    #[relation(direct(User))]
    Viewer,
}

#[derive(Namespace)]
enum Group {
    #[relation(direct(User))]
    Member,
}

#[derive(Namespace)]
enum Document {
    #[relation(direct(User))]
    Owner,
    #[relation(union(Owner, direct(User)))]
    Editor,
    #[relation(union(Editor, direct(User)))]
    Viewer,
}

#[test]
fn the_typed_form_asks_on_the_relations_own_namespace() {
    let questions = Questions::can(
        User::subject("alice").expect("a subject"),
        Folder::Viewer,
        "a",
    )
    .expect("a valid question")
    .and_can(
        User::subject("bob").expect("a subject"),
        Folder::Viewer,
        "b",
    )
    .expect("a valid question");
    assert_eq!(
        questions.iter().cloned().collect::<Vec<_>>(),
        vec![
            (obj("folder", "a"), rn("viewer"), user("alice")),
            (obj("folder", "b"), rn("viewer"), user("bob")),
        ]
    );
    assert_eq!(questions.len(), 2);
    assert!(!questions.is_empty());
}

#[test]
fn the_typed_form_refuses_an_invalid_object() {
    let refused = Questions::can(
        User::subject("alice").expect("a subject"),
        Folder::Viewer,
        "not an id",
    )
    .expect_err("an invalid object id");
    assert!(matches!(refused, AuthzError::InvalidCanonicalId { .. }));
}

// ── Answers ──────────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn answers_come_in_the_order_asked_and_a_duplicate_is_answered_each_time() {
    let e = engine(&[tuple(obj("document", "readme"), "owner", user("bob"))]).await;
    let questions = ask(&[
        (obj("document", "readme"), "owner", user("eve")),
        (obj("document", "readme"), "owner", user("bob")),
        (obj("document", "readme"), "editor", user("bob")),
        (obj("document", "readme"), "owner", user("bob")),
        (obj("document", "readme"), "owner", user("eve")),
    ]);
    assert_eq!(
        answers(&e, &questions).await.expect("answered"),
        vec![false, true, true, true, false]
    );
}

#[tokio::test]
async fn two_questions_that_differ_only_in_subject_get_their_own_answers() {
    let e = engine(&[
        tuple(obj("group", "eng"), "member", user("alice")),
        tuple(obj("document", "readme"), "owner", members_of("eng")),
    ])
    .await;
    for (first, second, want) in [
        ("alice", "mallory", vec![true, false]),
        ("mallory", "alice", vec![false, true]),
    ] {
        let questions = ask(&[
            (obj("document", "readme"), "viewer", user(first)),
            (obj("document", "readme"), "viewer", user(second)),
        ]);
        assert_eq!(answers(&e, &questions).await.expect("answered"), want);
    }
}

#[tokio::test]
async fn a_decision_cut_short_by_a_cycle_is_not_shared_with_a_later_question() {
    // eng's members include ops's and web's, ops's include eng's, and only web holds alice.
    // Asked about eng first, ops is decided on a path that already holds eng, so it is denied
    // there; asked alone, ops reaches alice through eng and web.
    let e = engine(&[
        tuple(obj("group", "eng"), "member", members_of("ops")),
        tuple(obj("group", "eng"), "member", members_of("web")),
        tuple(obj("group", "ops"), "member", members_of("eng")),
        tuple(obj("group", "web"), "member", user("alice")),
    ])
    .await;
    let questions = ask(&[
        (obj("group", "eng"), "member", user("alice")),
        (obj("group", "ops"), "member", user("alice")),
        (obj("group", "eng"), "member", user("alice")),
    ]);
    assert_eq!(
        answers(&e, &questions).await.expect("answered"),
        one_by_one(&e, &questions).await.expect("answered alone"),
    );
    assert_eq!(
        answers(&e, &questions).await.expect("answered"),
        vec![true, true, true]
    );
}

#[tokio::test]
async fn a_window_is_judged_at_the_scopes_one_now_for_every_question() {
    const FROM: i64 = 1_790_845_200;
    const UNTIL: i64 = FROM + 8 * 3600;
    let window = CaveatContext::new()
        .with("from", CaveatValue::Timestamp(FROM))
        .with("until", CaveatValue::Timestamp(UNTIL));
    let on_shift = |document: &str| {
        tuple(obj("document", document), "editor", user("erin")).with_caveat(Caveat::new(
            CaveatName::new("on_duty").expect("a valid caveat"),
            window.clone(),
        ))
    };
    let e = engine(&[on_shift("rota"), on_shift("log")]).await;
    let questions = ask(&[
        (obj("document", "rota"), "editor", user("erin")),
        (obj("document", "log"), "viewer", user("erin")),
    ]);
    let at = |seconds: i64| WallTime::from_unix_seconds(u64::try_from(seconds).expect("positive"));
    for (now, want) in [
        (FROM - 1, vec![false, false]),
        (FROM, vec![true, true]),
        (UNTIL - 1, vec![true, true]),
        (UNTIL, vec![false, false]),
    ] {
        e.store().inner.set_now(at(now));
        assert_eq!(
            answers(&e, &questions).await.expect("answered"),
            want,
            "at {now}"
        );
    }
}

#[tokio::test]
async fn the_set_index_is_not_consulted() {
    // The index says alice is a member; the store, which the answers come from, holds nothing.
    let indexed = [tuple(obj("group", "eng"), "member", user("alice"))];
    let index = Arc::new(TransitiveClosureIndex::build(
        &schema(),
        &indexed,
        HybridClock::now(),
    ));
    let e = engine(&[]).await.with_set_index(index);
    let questions = ask(&[(obj("group", "eng"), "member", user("alice"))]);
    assert_eq!(
        answers(&e, &questions).await.expect("answered"),
        vec![false]
    );
}

// ── Equivalence with asking each question alone ──────────────────────────────────────────

/// A small deterministic generator, so a failing mix is reproduced from its seed.
struct Mix(u64);

impl Mix {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % u64::try_from(below).expect("fits")).expect("fits")
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.next(from.len())]
    }
}

const USERS: [&str; 4] = ["alice", "bob", "carol", "dave"];
const GROUPS: [&str; 3] = ["eng", "ops", "all"];
const FOLDERS: [&str; 2] = ["shared", "private"];
const DOCUMENTS: [&str; 3] = ["readme", "plan", "notes"];

/// Direct, userset (cycles among groups included), tuple-to-userset, exclusion and wildcard
/// tuples, drawn from a small universe so the questions reach them.
fn generated_tuples(mix: &mut Mix) -> Vec<RelationTuple> {
    let mut tuples = Vec::new();
    for _ in 0..(6 + mix.next(10)) {
        let drawn = match mix.next(9) {
            0 => tuple(
                obj("group", mix.pick(&GROUPS)),
                "member",
                user(mix.pick(&USERS)),
            ),
            1 => tuple(
                obj("group", mix.pick(&GROUPS)),
                "member",
                members_of(mix.pick(&GROUPS)),
            ),
            2 => tuple(
                obj("folder", mix.pick(&FOLDERS)),
                "viewer",
                members_of(mix.pick(&GROUPS)),
            ),
            3 => tuple(
                obj("folder", mix.pick(&FOLDERS)),
                "viewer",
                user(mix.pick(&USERS)),
            ),
            4 => tuple(
                obj("document", mix.pick(&DOCUMENTS)),
                "owner",
                members_of(mix.pick(&GROUPS)),
            ),
            5 => tuple(
                obj("document", mix.pick(&DOCUMENTS)),
                "parent",
                SubjectRef::leaf(
                    nn("folder"),
                    CanonicalId::new(mix.pick(&FOLDERS)).expect("a valid id"),
                ),
            ),
            6 => tuple(
                obj("document", mix.pick(&DOCUMENTS)),
                "banned",
                user(mix.pick(&USERS)),
            ),
            7 => tuple(
                obj("document", mix.pick(&DOCUMENTS)),
                "viewer",
                SubjectRef::wildcard(nn("user")),
            ),
            _ => tuple(
                obj("document", mix.pick(&DOCUMENTS)),
                "editor",
                user(mix.pick(&USERS)),
            ),
        };
        tuples.push(drawn);
    }
    tuples
}

fn generated_questions(mix: &mut Mix) -> Questions {
    let mut questions = Vec::new();
    for _ in 0..(1 + mix.next(24)) {
        let subject = user(mix.pick(&USERS));
        let question = match mix.next(4) {
            0 => (obj("group", mix.pick(&GROUPS)), "member", subject),
            1 => (obj("folder", mix.pick(&FOLDERS)), "viewer", subject),
            _ => (
                obj("document", mix.pick(&DOCUMENTS)),
                ["owner", "editor", "viewer"][mix.next(3)],
                subject,
            ),
        };
        questions.push(question);
    }
    ask(&questions)
}

#[tokio::test]
async fn the_answers_equal_asking_each_question_alone() {
    for seed in 1..=200_u64 {
        let mut mix = Mix(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let tuples = generated_tuples(&mut mix);
        let questions = generated_questions(&mut mix);
        for parallel_fanout in [false, true] {
            let limits = EvalLimits {
                parallel_fanout,
                ..EvalLimits::default()
            };
            let e = engine_limited(RecordingStore::new(), &tuples, limits).await;
            assert_eq!(
                answers(&e, &questions).await.expect("answered together"),
                one_by_one(&e, &questions).await.expect("answered alone"),
                "seed {seed}, parallel {parallel_fanout}: {tuples:?} asked {questions:?}"
            );
        }
    }
}

// ── Shared sub-questions and bounds ──────────────────────────────────────────────────────

#[tokio::test]
async fn a_shared_sub_question_is_read_once_per_call() {
    let e = engine(&[
        tuple(obj("team", "board"), "chair", user("alice")),
        tuple(obj("team", "board"), "auditor", user("alice")),
    ])
    .await;
    let capabilities = capabilities();
    let questions = capabilities
        .iter()
        .map(|(capability, _)| (obj("team", "board"), capability.as_str(), user("alice")))
        .collect::<Vec<_>>();
    let got = answers(&e, &ask(&questions)).await.expect("answered");

    let want = capabilities
        .iter()
        .map(|(_, roles)| roles.contains(&"chair") || roles.contains(&"auditor"))
        .collect::<Vec<_>>();
    assert_eq!(got, want);
    let reads = e.store().reads();
    let mut distinct = reads.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(reads.len(), distinct.len(), "a read repeated: {reads:#?}");
    for role in ROLES {
        assert!(
            reads.contains(&format!("edge team:board#{role}@user:alice")),
            "the {role} edge is looked up: {reads:#?}"
        );
    }
}

#[tokio::test]
async fn each_question_is_held_to_the_read_bound_as_if_asked_alone() {
    // A denied direct question reads the subject, the wildcard and the usersets: three reads.
    let limits = EvalLimits {
        max_reads: 3,
        ..EvalLimits::default()
    };
    let e = engine_limited(RecordingStore::new(), &[], limits).await;
    let questions = ask(&ROLES.map(|role| (obj("team", "board"), role, user("mallory"))));
    assert_eq!(
        one_by_one(&e, &questions).await.expect("each alone passes"),
        vec![false; ROLES.len()]
    );
    let reads_alone = e.store().reads().len();
    assert_eq!(
        answers(&e, &questions).await.expect("together passes too"),
        vec![false; ROLES.len()]
    );
    let reads_together = e.store().reads().len() - reads_alone;
    assert!(reads_together > limits.max_reads, "{reads_together} reads");
}

// ── Errors fail the whole call ───────────────────────────────────────────────────────────

/// A question asked first, so a failure after it shows that no answer is returned.
fn answerable() -> (ObjectRef, &'static str, SubjectRef) {
    (obj("document", "readme"), "owner", user("bob"))
}

#[tokio::test]
async fn an_unknown_namespace_or_relation_fails_the_whole_call() {
    let e = engine(&[tuple(obj("document", "readme"), "owner", user("bob"))]).await;
    let unknown_namespace = ask(&[answerable(), (obj("widget", "x"), "owner", user("bob"))]);
    assert!(matches!(
        answers(&e, &unknown_namespace).await,
        Err(AuthzError::UndefinedNamespace { .. })
    ));
    let unknown_relation = ask(&[answerable(), (obj("document", "x"), "ghost", user("bob"))]);
    assert!(matches!(
        answers(&e, &unknown_relation).await,
        Err(AuthzError::UndefinedRelation { .. })
    ));
}

#[tokio::test]
async fn a_depth_or_read_bound_fails_the_whole_call() {
    let deep = ask(&[
        answerable(),
        (obj("document", "readme"), "viewer", user("eve")),
    ]);
    let shallow = EvalLimits {
        max_depth: 1,
        ..EvalLimits::default()
    };
    let e = engine_limited(RecordingStore::new(), &[], shallow).await;
    assert!(matches!(
        answers(&e, &deep).await,
        Err(AuthzError::DepthExceeded { depth: 1 })
    ));

    let thin = EvalLimits {
        max_reads: 4,
        ..EvalLimits::default()
    };
    let e = engine_limited(RecordingStore::new(), &[], thin).await;
    assert!(matches!(
        answers(&e, &deep).await,
        Err(AuthzError::BudgetExceeded { budget: 4 })
    ));
}

#[tokio::test]
async fn an_implausible_clock_fails_the_whole_call() {
    let e = engine(&[]).await;
    e.store().inner.set_now(WallTime::from_unix_nanos(0));
    let refused = answers(&e, &ask(&[answerable()]))
        .await
        .expect_err("an evaluation at the epoch");
    assert_eq!(refused.error_code(), "AUTHZ_020");
}

#[tokio::test]
async fn a_failing_store_fails_the_whole_call() {
    // The first question is decided on its first read; the second fails on its third.
    let e = engine_with(
        RecordingStore::failing_at(4),
        &[tuple(obj("document", "readme"), "owner", user("bob"))],
    )
    .await;
    let questions = ask(&[
        answerable(),
        (obj("document", "plan"), "owner", user("bob")),
    ]);
    assert!(matches!(
        answers(&e, &questions).await,
        Err(AuthzError::StorageDecode(_))
    ));
}

// ── Through the authorizer ───────────────────────────────────────────────────────────────

/// The authorizer over the recording store, granted `tuples`.
async fn authorizer_with(
    store: RecordingStore,
    tuples: &[RelationTuple],
) -> NativeEngine<RecordingStore> {
    NativeEngine::from_engine(engine_with(store, tuples).await)
}

#[tokio::test]
async fn the_authorizer_answers_every_question_from_one_read_scope_in_the_order_asked() {
    let store = RecordingStore::new();
    let authz = authorizer_with(
        store.clone(),
        &[
            tuple(obj("document", "readme"), "owner", user("bob")),
            tuple(obj("group", "eng"), "member", user("alice")),
        ],
    )
    .await;
    let questions = ask(&[
        (obj("group", "eng"), "member", user("bob")),
        (obj("document", "readme"), "editor", user("bob")),
        (obj("group", "eng"), "member", user("alice")),
        (obj("group", "eng"), "member", user("bob")),
    ]);

    let response = Authorizer::check_many(&authz, questions, Consistency::default())
        .await
        .expect("answered");

    assert_eq!(response.answers, vec![false, true, true, false]);
    assert_eq!(store.scopes().len(), 1, "one read scope");
}

#[tokio::test]
async fn the_authorizer_reads_at_the_consistency_it_is_given() {
    let store = RecordingStore::new();
    let authz = authorizer_with(store.clone(), &[]).await;
    let written = Authorizer::write(
        &authz,
        &[tuple(obj("document", "readme"), "owner", user("bob"))],
    )
    .await
    .expect("granted");
    let questions = ask(&[(obj("document", "readme"), "owner", user("bob"))]);

    let fresh = Consistency::AtLeastAsFresh(written);
    let response = Authorizer::check_many(&authz, questions.clone(), fresh.clone())
        .await
        .expect("answered");
    assert_eq!(response.answers, vec![true]);
    Authorizer::check_many(&authz, questions, Consistency::FullConsistency)
        .await
        .expect("answered");

    assert_eq!(store.scopes(), vec![fresh, Consistency::FullConsistency]);
}

#[tokio::test]
async fn the_authorizer_never_consults_the_set_index() {
    // The index covers the question and says alice is a member; the store holds nothing.
    let indexed = [tuple(obj("group", "eng"), "member", user("alice"))];
    let index = Arc::new(TransitiveClosureIndex::build(
        &schema(),
        &indexed,
        HybridClock::now(),
    ));
    let authz = NativeEngine::from_engine(engine(&[]).await.with_set_index(index));
    let single = Authorizer::check(
        &authz,
        obj("group", "eng"),
        rn("member"),
        user("alice"),
        CaveatContext::new(),
        Consistency::default(),
    )
    .await
    .expect("a single check");
    assert!(single.allowed, "a single check is answered by the index");

    let questions = ask(&[(obj("group", "eng"), "member", user("alice"))]);
    let response = Authorizer::check_many(&authz, questions, Consistency::default())
        .await
        .expect("answered");
    assert_eq!(response.answers, vec![false]);
}

#[tokio::test]
async fn every_answer_comes_from_the_one_read_point() {
    let store = RecordingStore::new();
    let authz = authorizer_with(store.clone(), &[]).await;
    // Another writer grants both while the first question is being read.
    store.write_meanwhile(&[
        tuple(obj("document", "readme"), "owner", user("bob")),
        tuple(obj("document", "plan"), "owner", user("bob")),
    ]);
    let questions = ask(&[
        (obj("document", "readme"), "owner", user("bob")),
        (obj("document", "plan"), "owner", user("bob")),
    ]);

    let during = Authorizer::check_many(&authz, questions.clone(), Consistency::default())
        .await
        .expect("answered");
    assert_eq!(during.answers, vec![false, false], "neither grant is seen");

    let after = Authorizer::check_many(&authz, questions, Consistency::default())
        .await
        .expect("answered");
    assert_eq!(after.answers, vec![true, true], "both grants are seen");
}

#[tokio::test]
async fn an_engine_error_fails_the_authorizers_call_with_that_error() {
    let granted = [tuple(obj("document", "readme"), "owner", user("bob"))];
    let unknown_relation = ask(&[answerable(), (obj("document", "x"), "ghost", user("bob"))]);
    let authz = authorizer_with(RecordingStore::new(), &granted).await;
    assert!(matches!(
        Authorizer::check_many(&authz, unknown_relation, Consistency::default()).await,
        Err(AuthzError::UndefinedRelation { .. })
    ));

    // The first question is decided on its first read; the second fails on its third.
    let authz = authorizer_with(RecordingStore::failing_at(4), &granted).await;
    let questions = ask(&[
        answerable(),
        (obj("document", "plan"), "owner", user("bob")),
    ]);
    assert!(matches!(
        Authorizer::check_many(&authz, questions, Consistency::default()).await,
        Err(AuthzError::StorageDecode(_))
    ));
}

#[tokio::test]
async fn the_authorizer_refuses_a_set_over_the_limit_before_a_read_scope_opens() {
    let store = RecordingStore::new();
    let authz = authorizer_with(store.clone(), &[]).await;
    let over = (0..Questions::LIMIT).fold(ask(&[answerable()]), |questions, _| {
        questions.and(obj("document", "readme"), rn("owner"), user("bob"))
    });

    let refused = Authorizer::check_many(&authz, over, Consistency::default())
        .await
        .expect_err("one over the limit");

    assert!(matches!(
        refused,
        AuthzError::TooManyQuestions {
            asked: 257,
            limit: 256
        }
    ));
    assert_eq!(refused.error_code(), "AUTHZ_031");
    assert_eq!(refused.http_status_code(), 500);
    assert!(store.scopes().is_empty(), "no read scope was opened");
    assert!(store.reads().is_empty(), "nothing was read");
}

#[tokio::test]
async fn many_questions_are_asked_through_the_object_safe_handle_in_app_state() {
    #[derive(Clone)]
    struct AppState {
        authz: Arc<dyn DynAuthorizer>,
    }
    impl HasAuthorizer for AppState {
        fn authorizer(&self) -> &dyn DynAuthorizer {
            self.authz.as_ref()
        }
    }

    let authz = authorizer_with(
        RecordingStore::new(),
        &[tuple(obj("document", "readme"), "owner", user("bob"))],
    )
    .await;
    let state = AppState {
        authz: Arc::new(authz),
    };
    let questions = ask(&[
        (obj("document", "readme"), "editor", user("bob")),
        (obj("document", "readme"), "owner", user("alice")),
    ]);

    let response = state
        .authorizer()
        .check_many(questions, Consistency::default())
        .await
        .expect("answered");

    assert_eq!(response.answers, vec![true, false]);
    assert_eq!(response.evaluated_at.backend(), BackendTag::Memory);
}

// ── The fluent form ──────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn the_fluent_form_answers_many_relations_of_one_object_in_order_from_one_read_scope() {
    let store = RecordingStore::new();
    let authz = authorizer_with(
        store.clone(),
        &[tuple(obj("document", "readme"), "editor", user("alice"))],
    )
    .await;

    let answers = authz
        .can_each(
            User::subject("alice"),
            [Document::Owner, Document::Editor, Document::Viewer],
            "readme",
        )
        .await
        .expect("answered");

    assert_eq!(answers, vec![false, true, true]);
    assert_eq!(store.scopes().len(), 1, "one read scope");
}

#[tokio::test]
async fn the_fluent_form_mixes_objects_namespaces_and_subjects_in_one_call() {
    let store = RecordingStore::new();
    let authz = authorizer_with(
        store.clone(),
        &[
            tuple(obj("document", "readme"), "owner", user("bob")),
            tuple(obj("group", "eng"), "member", user("alice")),
            tuple(obj("folder", "shared"), "viewer", user("bob")),
        ],
    )
    .await;

    let answers = authz
        .can_each(User::subject("alice"), [Document::Editor], "readme")
        .and_can(User::subject("alice"), Group::Member, "eng")
        .and_can_each(
            User::subject("bob"),
            [Document::Owner, Document::Viewer],
            "readme",
        )
        .and_can(User::subject("bob"), Folder::Viewer, "shared")
        .and_can(User::subject("bob"), Group::Member, "eng")
        .await
        .expect("answered");

    assert_eq!(answers, vec![false, true, true, true, true, false]);
    assert_eq!(store.scopes().len(), 1, "one read scope");
}

#[tokio::test]
async fn the_fluent_response_carries_the_answers_and_the_one_zookie() {
    let authz = authorizer_with(
        RecordingStore::new(),
        &[tuple(obj("document", "readme"), "owner", user("bob"))],
    )
    .await;

    let response = authz
        .can_each(
            User::subject("bob"),
            [Document::Owner, Document::Editor],
            "readme",
        )
        .and_can(User::subject("alice"), Document::Viewer, "readme")
        .response()
        .await
        .expect("answered");

    assert_eq!(response.answers, vec![true, true, false]);
    assert_eq!(response.evaluated_at.backend(), BackendTag::Memory);
}

#[tokio::test]
async fn the_fluent_form_tunes_its_freshness_as_a_single_can_does() {
    let store = RecordingStore::new();
    let authz = authorizer_with(store.clone(), &[]).await;
    let written = authz
        .grant(User::subject("bob"), Document::Owner, "readme")
        .await
        .expect("granted");

    // The default freshness is the one a single `can` reads at.
    authz
        .can(User::subject("bob"), Document::Owner, "readme")
        .await
        .expect("a single check");
    authz
        .can_each(User::subject("bob"), [Document::Owner], "readme")
        .await
        .expect("answered");
    let fresh = authz
        .can_each(User::subject("bob"), [Document::Owner], "readme")
        .at_least_as_fresh(written.clone())
        .await
        .expect("answered");
    assert_eq!(fresh, vec![true]);
    authz
        .can_each(User::subject("bob"), [Document::Owner], "readme")
        .consistency(Consistency::FullConsistency)
        .await
        .expect("answered");

    let scopes = store.scopes();
    assert_eq!(
        scopes[1..],
        [
            scopes[0].clone(),
            Consistency::AtLeastAsFresh(written),
            Consistency::FullConsistency,
        ]
    );
}

#[tokio::test]
async fn an_argument_that_fails_to_validate_is_the_calls_error_when_awaited() {
    let store = RecordingStore::new();
    let authz = authorizer_with(store.clone(), &[]).await;

    let bad_object = authz
        .can_each(User::subject("alice"), [Document::Viewer], "not an id")
        .and_can(User::subject("alice"), Group::Member, "eng")
        .await
        .expect_err("an invalid object id");
    assert!(matches!(bad_object, AuthzError::InvalidCanonicalId { .. }));
    assert_eq!(bad_object.error_code(), "AUTHZ_006");
    assert_eq!(bad_object.http_status_code(), 400);

    let bad_subject = authz
        .can_each(User::subject("alice"), [Document::Viewer], "readme")
        .and_can(User::subject("not an id"), Group::Member, "eng")
        .response()
        .await
        .expect_err("an invalid subject id");
    assert!(matches!(bad_subject, AuthzError::InvalidCanonicalId { .. }));
    assert_eq!(bad_subject.error_code(), "AUTHZ_006");
    assert_eq!(bad_subject.http_status_code(), 400);

    assert!(store.scopes().is_empty(), "no read scope was opened");
}

// ── A hand-written relation with an invalid name ─────────────────────────────────────────

/// A hand-written relation whose name is not a safe identifier.
struct Misnamed;

impl fundamental_authz::schema::Relation for Misnamed {
    fn relation_name(&self) -> &'static str {
        "not a name"
    }
}

impl fundamental_authz::schema::Namespace for Misnamed {
    const NAME: &'static str = "document";
    type Relation = Self;
    fn ir() -> NamespaceIr {
        NamespaceIr::new(nn(Self::NAME), vec![])
    }
}

fn assert_misnamed(refused: &AuthzError) {
    assert!(
        matches!(
            refused,
            AuthzError::InvalidName {
                kind: "relation",
                ..
            }
        ),
        "{refused:?}"
    );
    assert_eq!(refused.error_code(), "AUTHZ_001");
    assert_eq!(refused.http_status_code(), 400);
}

#[tokio::test]
async fn a_misnamed_relation_is_refused_by_can_grant_revoke_and_list_and_nothing_is_written() {
    let store = RecordingStore::new();
    let authz = authorizer_with(store.clone(), &[]).await;

    let can = authz
        .can(User::subject("alice"), Misnamed, "readme")
        .await
        .expect_err("a misnamed relation");
    assert_misnamed(&can);
    let granted = authz
        .grant(User::subject("alice"), Misnamed, "readme")
        .await
        .expect_err("a misnamed relation");
    assert_misnamed(&granted);
    let revoked = authz
        .revoke(User::subject("alice"), Misnamed, "readme")
        .await
        .expect_err("a misnamed relation");
    assert_misnamed(&revoked);
    let listed = authz
        .list(User::subject("alice"), Misnamed)
        .await
        .expect_err("a misnamed relation");
    assert_misnamed(&listed);
    let asked = authz
        .can_each(User::subject("alice"), [Document::Viewer], "readme")
        .and_can(User::subject("alice"), Misnamed, "readme")
        .await
        .expect_err("a misnamed relation");
    assert_misnamed(&asked);

    assert_eq!(store.writes(), 0, "nothing was written or deleted");
    assert!(store.scopes().is_empty(), "no read scope was opened");
    assert!(store.reads().is_empty(), "nothing was read");
}

#[tokio::test]
async fn the_fluent_form_works_on_the_object_safe_handle_in_app_state() {
    #[derive(Clone)]
    struct AppState {
        authz: Arc<dyn DynAuthorizer>,
    }

    let authz = authorizer_with(
        RecordingStore::new(),
        &[tuple(obj("document", "readme"), "owner", user("bob"))],
    )
    .await;
    let state = AppState {
        authz: Arc::new(authz),
    };

    let answers = state
        .authz
        .can_each(
            User::subject("bob"),
            [Document::Owner, Document::Editor, Document::Viewer],
            "readme",
        )
        .and_can(User::subject("alice"), Document::Viewer, "readme")
        .await
        .expect("answered");
    assert_eq!(answers, vec![true, true, true, false]);

    let handle: &dyn DynAuthorizer = state.authz.as_ref();
    let through_the_trait_object = handle
        .can_each(User::subject("alice"), [Document::Owner], "readme")
        .await
        .expect("answered");
    assert_eq!(through_the_trait_object, vec![false]);
}

// ── The call's span ──────────────────────────────────────────────────────────────────────

<<<<<<< HEAD
/// The name and fields of every span opened outside the tuple store, whose reads open spans
/// of their own as they do for a single check.
fn above_the_store(spans: &Spans) -> Vec<(&'static str, BTreeMap<String, String>)> {
    spans
        .opened()
        .into_iter()
        .filter(|(target, _, _)| !target.starts_with("fundamental_authz::backend"))
        .map(|(_, name, fields)| (name, fields))
        .collect()
||||||| 3bc8e844
/// One span: its id, its module, its name, and the fields it was given or later recorded.
type OpenedSpan = (u64, &'static str, &'static str, BTreeMap<String, String>);

/// Every span opened while it is a layer of the default subscriber.
#[derive(Clone, Default)]
struct Spans(Arc<Mutex<Vec<OpenedSpan>>>);

impl Spans {
    /// The name and fields of every span opened outside the tuple store, whose reads open
    /// spans of their own as they do for a single check.
    fn above_the_store(&self) -> Vec<(&'static str, BTreeMap<String, String>)> {
        self.0
            .lock()
            .expect("not poisoned")
            .iter()
            .filter(|(_, target, _, _)| !target.starts_with("fundamental_authz::backend"))
            .map(|(_, _, name, fields)| (*name, fields.clone()))
            .collect()
    }
}

struct FieldValues<'a>(&'a mut BTreeMap<String, String>);

impl Visit for FieldValues<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0.insert(field.name().to_owned(), format!("{value:?}"));
    }
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Spans {
    fn on_new_span(&self, span: &Attributes<'_>, id: &Id, _ctx: Context<'_, S>) {
        let mut fields = BTreeMap::new();
        span.record(&mut FieldValues(&mut fields));
        self.0.lock().expect("not poisoned").push((
            id.into_u64(),
            span.metadata().target(),
            span.metadata().name(),
            fields,
        ));
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, _ctx: Context<'_, S>) {
        let mut opened = self.0.lock().expect("not poisoned");
        // The latest span with this id: the registry reuses the id of a closed span.
        if let Some((_, _, _, fields)) = opened
            .iter_mut()
            .rev()
            .find(|(opened, _, _, _)| *opened == id.into_u64())
        {
            values.record(&mut FieldValues(fields));
        }
    }
=======
/// One span: its id, its module, its name, and the fields it was given or later recorded.
type OpenedSpan = (u64, &'static str, &'static str, BTreeMap<String, String>);

/// Every span opened while it is a layer of the default subscriber.
#[derive(Clone, Default)]
struct Spans(Arc<Mutex<Vec<OpenedSpan>>>);

impl Spans {
    /// The name and fields of every span opened outside the tuple store, whose reads open
    /// spans of their own as they do for a single check.
    fn above_the_store(&self) -> Vec<(&'static str, BTreeMap<String, String>)> {
        self.0
            .lock()
            .expect("not poisoned")
            .iter()
            .filter(|(_, target, _, _)| !target.starts_with("fundamental_authz::backend"))
            .map(|(_, _, name, fields)| (*name, fields.clone()))
            .collect()
    }
}

struct FieldValues<'a>(&'a mut BTreeMap<String, String>);

impl Visit for FieldValues<'_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().to_owned(), value.to_owned());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0.insert(field.name().to_owned(), format!("{value:?}"));
    }
}

/// One event: its level, its module, and its fields.
type RecordedEvent = (Level, &'static str, BTreeMap<String, String>);

/// Every event raised while it is a layer of the default subscriber.
#[derive(Clone, Default)]
struct Events(Arc<Mutex<Vec<RecordedEvent>>>);

impl Events {
    fn recorded(&self) -> Vec<RecordedEvent> {
        self.0.lock().expect("not poisoned").clone()
    }
}

impl<S: Subscriber> Layer<S> for Events {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let mut fields = BTreeMap::new();
        event.record(&mut FieldValues(&mut fields));
        self.0.lock().expect("not poisoned").push((
            *event.metadata().level(),
            event.metadata().target(),
            fields,
        ));
    }
}

#[tokio::test]
async fn a_refused_argument_is_a_debug_event_with_its_code_and_no_warning() {
    let store = RecordingStore::new();
    let authz = authorizer_with(store.clone(), &[]).await;
    let events = Events::default();

    {
        let subscriber = Registry::default().with(events.clone().with_filter(LevelFilter::DEBUG));
        let _default = set_default(subscriber);
        authz
            .can_each(User::subject("alice"), [Document::Viewer], "not an id")
            .await
            .expect_err("an invalid object id");
    }

    let events = events.recorded();
    let [(level, target, fields)] = events.as_slice() else {
        panic!("one event for the refusal: {events:?}");
    };
    assert_eq!(*level, Level::DEBUG, "the caller logs the error it handles");
    assert!(
        target.starts_with("fundamental_authz::authorizer"),
        "{target}"
    );
    assert_eq!(fields.get("code").map(String::as_str), Some("AUTHZ_006"));
    assert!(store.scopes().is_empty(), "no read scope was opened");
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Spans {
    fn on_new_span(&self, span: &Attributes<'_>, id: &Id, _ctx: Context<'_, S>) {
        let mut fields = BTreeMap::new();
        span.record(&mut FieldValues(&mut fields));
        self.0.lock().expect("not poisoned").push((
            id.into_u64(),
            span.metadata().target(),
            span.metadata().name(),
            fields,
        ));
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, _ctx: Context<'_, S>) {
        let mut opened = self.0.lock().expect("not poisoned");
        // The latest span with this id: the registry reuses the id of a closed span.
        if let Some((_, _, _, fields)) = opened
            .iter_mut()
            .rev()
            .find(|(opened, _, _, _)| *opened == id.into_u64())
        {
            values.record(&mut FieldValues(fields));
        }
    }
>>>>>>> origin/main
}

#[tokio::test]
async fn one_span_per_call_carries_the_counts_and_no_question() {
    let authz = authorizer_with(
        RecordingStore::new(),
        &[tuple(obj("document", "readme"), "owner", user("bob"))],
    )
    .await;
    let questions = ask(&[
        (obj("document", "readme"), "owner", user("bob")),
        (obj("document", "readme"), "editor", user("bob")),
        (obj("document", "plan"), "owner", user("bob")),
    ]);
    let spans = Spans::default();

    {
        // The default level: what an app logs unless it asks for more.
        let subscriber = Registry::default().with(spans.clone().with_filter(LevelFilter::INFO));
        let _default = set_default(subscriber);
        Authorizer::check_many(&authz, questions, Consistency::default())
            .await
            .expect("answered");
    }

    // One span for the call, none per question, and it carries counts only.
    let spans = above_the_store(&spans);
    let [(name, call)] = spans.as_slice() else {
        panic!("one span for the call: {spans:?}");
    };
    assert_eq!(*name, "authz.check_many");
    assert_eq!(
        call.keys().map(String::as_str).collect::<Vec<_>>(),
        vec!["allowed", "questions", "reads"]
    );
    assert_eq!(call.get("questions").map(String::as_str), Some("3"));
    assert_eq!(call.get("allowed").map(String::as_str), Some("2"));
    let reads: usize = call
        .get("reads")
        .expect("the reads used")
        .parse()
        .expect("a count");
    assert!(reads > 0, "{reads} reads");
}

// ── The size limit ───────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_set_over_the_limit_is_refused_before_any_read() {
    assert_eq!(Questions::LIMIT, 256);
    let at_limit = (1..Questions::LIMIT).fold(ask(&[answerable()]), |questions, _| {
        questions.and(obj("document", "readme"), rn("owner"), user("bob"))
    });
    let e = engine(&[]).await;
    assert_eq!(
        answers(&e, &at_limit)
            .await
            .expect("a set at the limit is answered")
            .len(),
        Questions::LIMIT
    );

    let e = engine(&[]).await;
    let over = at_limit.and(obj("document", "readme"), rn("owner"), user("bob"));
    let refused = answers(&e, &over).await.expect_err("one over the limit");
    assert!(matches!(
        refused,
        AuthzError::TooManyQuestions {
            asked: 257,
            limit: 256
        }
    ));
    assert_eq!(refused.error_code(), "AUTHZ_031");
    assert_eq!(refused.http_status_code(), 500);
    assert!(e.store().reads().is_empty(), "{:?}", e.store().reads());
}
