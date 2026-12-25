//! A repository needs nothing but the backend seam: here it runs over an engine written in
//! this file, which holds its instances in memory and names no driver.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use fundamental_core::model::typeql::Value;
use fundamental_macros::Entity;
use fundamental_typeql::{
    Answer, Backend, BackendTransaction, BeginOptions, Concept, Query, Row, TransactionKind,
    TypeqlError, TypeqlPool, TypeqlResult,
};

#[derive(Entity, Debug, Clone, PartialEq)]
struct Note {
    #[entity(id)]
    id: String,
    text: String,
    pinned: Option<bool>,
    tags: BTreeSet<String>,
}

/// What one instance owns.
type Instance = Vec<(String, Value)>;

/// An engine that understands exactly the queries a repository writes.
#[derive(Default)]
struct Memory {
    committed: Arc<Mutex<Vec<Instance>>>,
    /// Every query it was sent, as text and how many values came beside it.
    seen: Arc<Mutex<Vec<(String, usize)>>>,
}

/// A copy of the instances, written back on commit.
struct MemoryTransaction {
    committed: Arc<Mutex<Vec<Instance>>>,
    seen: Arc<Mutex<Vec<(String, usize)>>>,
    working: Vec<Instance>,
}

#[async_trait]
impl Backend for Memory {
    async fn begin(
        &self,
        _kind: TransactionKind,
        _options: &BeginOptions,
    ) -> TypeqlResult<Box<dyn BackendTransaction>> {
        Ok(Box::new(MemoryTransaction {
            committed: Arc::clone(&self.committed),
            seen: Arc::clone(&self.seen),
            working: self.committed.lock().expect("instances").clone(),
        }))
    }

    async fn ping(&self) -> TypeqlResult<()> {
        Ok(())
    }

    async fn schema(&self) -> TypeqlResult<String> {
        Ok(String::new())
    }
}

#[async_trait]
impl BackendTransaction for MemoryTransaction {
    async fn query(&mut self, query: &Query) -> TypeqlResult<Answer> {
        let body = query.body();
        self.seen
            .lock()
            .expect("queries")
            .push((body.to_owned(), query.bindings().len()));
        if body.starts_with("define") {
            return Ok(Answer::Done);
        }
        if body.starts_with("insert $e isa") {
            self.working.push(owned_in(body, query));
            return Ok(Answer::Done);
        }
        let key = bound(query, "id").map(|id| (word_before(body, " == $id"), id));
        let matches = |instance: &Instance| {
            key.as_ref()
                .is_none_or(|(label, id)| instance.contains(&((*label).to_owned(), id.clone())))
        };
        if body.ends_with("reduce $c = count;") {
            let count = self
                .working
                .iter()
                .filter(|instance| matches(instance))
                .count();
            return Ok(Answer::Rows(vec![counted(count)]));
        }
        if body.ends_with("select $a;") || body.ends_with("select $k, $a;") {
            let key_label = word_before(body, " $k;");
            let found = self.working.iter().filter(|instance| matches(instance));
            return Ok(Answer::Rows(
                found.flat_map(|i| rows_of(i, key_label)).collect(),
            ));
        }
        if body.ends_with("delete $e;") {
            self.working.retain(|instance| !matches(instance));
        } else if body.ends_with("delete has $a of $e;") {
            let kept = word_before(body, "; };");
            for instance in self.working.iter_mut().filter(|instance| matches(instance)) {
                instance.retain(|(label, _)| label == kept);
            }
        } else if body.contains(" insert $e has ") {
            let given = owned_in(
                body.split_once(" insert ").map_or("", |(_, insert)| insert),
                query,
            );
            for instance in self.working.iter_mut().filter(|instance| matches(instance)) {
                instance.extend(given.clone());
            }
        } else {
            return Err(TypeqlError::UnexpectedAnswer {
                expected: "a query a repository writes",
            });
        }
        Ok(Answer::Done)
    }

    async fn commit(self: Box<Self>) -> TypeqlResult<()> {
        *self.committed.lock().expect("instances") = self.working;
        Ok(())
    }

    async fn rollback(self: Box<Self>) -> TypeqlResult<()> {
        Ok(())
    }
}

/// The value bound to `name`.
fn bound(query: &Query, name: &str) -> Option<Value> {
    let (_, value) = query.bindings().iter().find(|(bound, _)| bound == name)?;
    Some(value.clone())
}

/// The word that ends where `marker` starts.
fn word_before<'b>(body: &'b str, marker: &str) -> &'b str {
    let before = body.split_once(marker).map_or("", |(before, _)| before);
    before.rsplit(' ').next().unwrap_or_default()
}

/// Every `has <label> == $<name>` of `text`, with the value bound to the name.
fn owned_in(text: &str, query: &Query) -> Instance {
    text.split("has ")
        .skip(1)
        .filter_map(|clause| {
            let (label, name) = clause.split_once(" == $")?;
            let value = bound(query, name.trim_end_matches([',', ';', ' ']))?;
            Some((label.to_owned(), value))
        })
        .collect()
}

/// The one row a count answers with.
fn counted(count: usize) -> Row {
    let count = i64::try_from(count).expect("a small count");
    Row::new(vec![(
        "c".to_owned(),
        Concept::Value(Value::Integer(count)),
    )])
}

/// One row per attribute `instance` owns, beside its key when the query selects one.
fn rows_of(instance: &Instance, key_label: &str) -> Vec<Row> {
    let attribute = |(label, value): &(String, Value)| Concept::Attribute {
        label: label.clone(),
        value: value.clone(),
    };
    let key = instance.iter().find(|(label, _)| label == key_label);
    instance
        .iter()
        .map(|owned| {
            let mut columns = vec![("a".to_owned(), attribute(owned))];
            columns.extend(key.map(|key| ("k".to_owned(), attribute(key))));
            Row::new(columns)
        })
        .collect()
}

fn note(id: &str, text: &str) -> Note {
    Note {
        id: id.to_owned(),
        text: text.to_owned(),
        pinned: Some(true),
        tags: BTreeSet::from(["a".to_owned(), "b".to_owned()]),
    }
}

#[tokio::test]
async fn a_repository_stores_reads_updates_and_deletes_over_a_hand_written_backend() {
    let pool = TypeqlPool::from_backend(Memory::default());
    pool.define::<Note>().await.expect("defined");
    let notes = pool.repository::<Note>();
    let (first, second) = (note("n1", "one"), note("n2", "two"));

    notes
        .insert_many(&[first.clone(), second.clone()])
        .await
        .expect("stored");

    assert_eq!(
        notes.find(&first.id).await.expect("read"),
        Some(first.clone())
    );
    assert_eq!(notes.find(&"n3".to_owned()).await.expect("read"), None);
    assert_eq!(notes.count().await.expect("counted"), 2);
    let mut listed = notes.all().await.expect("listed");
    listed.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(listed, [first.clone(), second.clone()]);

    let changed = Note {
        text: "one, again".to_owned(),
        pinned: None,
        tags: BTreeSet::new(),
        ..first
    };
    notes.update(&changed).await.expect("updated");
    assert_eq!(
        notes.find(&changed.id).await.expect("read"),
        Some(changed.clone())
    );

    assert!(notes.delete(&changed.id).await.expect("deleted"));
    assert!(!notes.exists(&changed.id).await.expect("asked"));
    assert_eq!(notes.all().await.expect("listed"), [second]);
}

#[tokio::test]
async fn a_transaction_over_it_keeps_its_writes_only_when_it_commits() {
    let pool = TypeqlPool::from_backend(Memory::default());
    let notes = pool.repository::<Note>();

    let tx = pool.begin(TransactionKind::Write).await.expect("begun");
    tx.repository::<Note>()
        .insert(&note("n1", "one"))
        .await
        .expect("written");
    tx.rollback().await.expect("rolled back");
    assert_eq!(notes.count().await.expect("counted"), 0);

    pool.transaction(async |tx| tx.repository::<Note>().insert(&note("n1", "one")).await)
        .await
        .expect("committed");
    assert_eq!(notes.count().await.expect("counted"), 1);
}

#[tokio::test]
async fn its_work_can_be_spawned_onto_another_task() {
    let pool = TypeqlPool::from_backend(Memory::default());

    // A handler's future must be `Send`: this compiles only if every future here is.
    let stored = tokio::spawn(async move {
        let notes = pool.repository::<Note>();
        let first = note("n1", "one");
        notes.insert(&first).await?;
        notes.update(&first).await?;
        pool.transaction(async |tx| {
            let within = tx.repository::<Note>();
            within.insert(&note("n2", "two")).await?;
            within.find(&first.id).await
        })
        .await?;
        notes.count().await
    })
    .await
    .expect("joined");

    assert_eq!(stored.expect("stored"), 2);
}

#[tokio::test]
async fn the_backend_is_handed_values_beside_the_text_and_never_inside_it() {
    let memory = Memory::default();
    let seen = Arc::clone(&memory.seen);
    let pool = TypeqlPool::from_backend(memory);
    let secret = "s3cret \"value\"; delete $e;";
    let written = Note {
        id: secret.to_owned(),
        text: secret.to_owned(),
        pinned: None,
        tags: BTreeSet::from([secret.to_owned()]),
    };

    let notes = pool.repository::<Note>();
    notes.insert(&written).await.expect("stored");
    assert_eq!(
        notes.find(&written.id).await.expect("read"),
        Some(written.clone())
    );
    notes.update(&written).await.expect("updated");
    assert!(notes.delete(&written.id).await.expect("deleted"));

    let seen = seen.lock().expect("queries");
    assert!(
        seen.iter().all(|(text, _)| !text.contains("s3cret")),
        "{seen:?}"
    );
    let (insert, bound) = &seen[0];
    assert!(insert.starts_with("insert $e isa note"), "{insert}");
    assert_eq!(*bound, 3, "the id, the text and the one tag");
}
