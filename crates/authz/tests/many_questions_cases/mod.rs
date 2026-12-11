//! What the many-question suites share: building tuples and questions, and recording spans.
//!
//! Included by the memory binary (`sql-memory`) and the SQL one (`sql`), so it uses only what
//! both build with.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use fundamental_authz::authorizer::Questions;
use fundamental_authz::schema::{NamespaceName, RelationName};
use fundamental_authz::tuple::{CanonicalId, ObjectRef, RelationTuple, SubjectRef};
use tracing::Subscriber;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::registry::LookupSpan;

// ── Tuples and questions ─────────────────────────────────────────────────────────────────

pub(crate) fn nn(name: &str) -> NamespaceName {
    NamespaceName::new(name).expect("a valid namespace")
}
pub(crate) fn rn(name: &str) -> RelationName {
    RelationName::new(name).expect("a valid relation")
}
pub(crate) fn obj(namespace: &str, id: &str) -> ObjectRef {
    ObjectRef::new(nn(namespace), CanonicalId::new(id).expect("a valid id"))
}
pub(crate) fn user(id: &str) -> SubjectRef {
    SubjectRef::leaf(nn("user"), CanonicalId::new(id).expect("a valid id"))
}
pub(crate) fn members_of(group: &str) -> SubjectRef {
    SubjectRef::userset(
        nn("group"),
        CanonicalId::new(group).expect("a valid id"),
        rn("member"),
    )
}
pub(crate) fn tuple(object: ObjectRef, relation: &str, subject: SubjectRef) -> RelationTuple {
    RelationTuple::new(object, rn(relation), subject)
}

/// The questions, in the order given; at least one.
pub(crate) fn ask(questions: &[(ObjectRef, &str, SubjectRef)]) -> Questions {
    let mut asked = questions.iter().cloned();
    let (object, relation, subject) = asked.next().expect("at least one question");
    asked.fold(
        Questions::new(object, rn(relation), subject),
        |questions, (object, relation, subject)| questions.and(object, rn(relation), subject),
    )
}

// ── Spans ────────────────────────────────────────────────────────────────────────────────

/// One span: its id, its target, its name, and the fields it was given or later recorded.
type OpenedSpan = (u64, &'static str, &'static str, BTreeMap<String, String>);

/// Every span opened while it is a layer of the default subscriber.
#[derive(Clone, Default)]
pub(crate) struct Spans(Arc<Mutex<Vec<OpenedSpan>>>);

impl Spans {
    /// The target, name and fields of every span opened, in order. A field holds its value's
    /// `Debug` form, so a string field is quoted.
    pub(crate) fn opened(&self) -> Vec<(&'static str, &'static str, BTreeMap<String, String>)> {
        self.0
            .lock()
            .expect("not poisoned")
            .iter()
            .map(|(_, target, name, fields)| (*target, *name, fields.clone()))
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
}
