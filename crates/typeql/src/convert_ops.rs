//! Converting in place: the stored values of one type's fields in transition, each sealed
//! (`sealing`) or opened (`unsealing`) where it is.
//!
//! One implementation for entities and relations and for both ways: a type is its label and
//! the [`SealedField`]s its instances hold that go the way asked for, and an instance is told
//! by its key. A value is still to convert when it is plain text under a `sealing` field, or an
//! envelope under an `unsealing` one, which the store tells by
//! [`SealedField::ENVELOPE`], as it does where that pattern is a field's marker.

use fundamental_core::model::typeql::{SealRefusal, SealedField, StringLiteral, Transition, Value};
use fundamental_db::{ResealOptions, ResealReport};
use fundamental_encryption::{
    EncryptedBytes, RowBinding, SharedKeyManager, decode_envelope, encode_envelope,
};
use tracing::{info, warn};

use crate::entity_ops::{attribute_of, count_of};
use crate::rewrite_ops::{Place, Rewrite, checked, rewrite};
use crate::sealer::{bound, refusal_of};
use crate::{Query, Row, TypeqlError, TypeqlPool, TypeqlResult, TypeqlTransaction};

/// The variable the key the last batch ended at is bound to.
const AFTER: &str = "after";

/// The fields in transition one way that the instances of one type hold.
pub(crate) struct Converting {
    /// The label of the entity or relation type whose instances are read: exactly that type.
    label: &'static str,
    way: Transition,
    fields: Vec<Field>,
}

/// One field in transition, ready to be asked for.
struct Field {
    sealed: SealedField,
    place: Place,
}

/// What one run converts with: the pool it reads and writes through, the pool's keys, and
/// how its batches are cut.
#[derive(Clone, Copy)]
struct Run<'a> {
    pool: &'a TypeqlPool,
    keys: &'a SharedKeyManager,
    options: &'a ResealOptions,
}

/// What became of one stored value that was read to be converted.
enum Outcome {
    /// What to store in its place.
    Converted(String),
    /// It is an envelope under a key, or a version of one, that is not held.
    NotHeld { key_id: String, key_version: u32 },
    /// It was not sealed, or did not open.
    Refused(SealRefusal),
}

impl Converting {
    /// The fields `each_field_in_transition` hands out for the type labelled `label` that go
    /// `way`.
    ///
    /// # Errors
    /// [`TypeqlError::Sealed`] when a field has no key to be bound to, and
    /// [`TypeqlError::InvalidModel`] for a label TypeQL cannot name.
    pub(crate) fn of(
        label: &'static str,
        each_field_in_transition: impl FnOnce(&mut dyn FnMut(&SealedField, Transition)),
        way: Transition,
    ) -> TypeqlResult<Self> {
        let mut found = Vec::new();
        each_field_in_transition(&mut |field, going| {
            if going == way {
                found.push(*field);
            }
        });
        let fields = found
            .into_iter()
            .map(|field| ready(label, field))
            .collect::<TypeqlResult<_>>()?;
        Ok(Self {
            label: checked(label, label)?,
            way,
            fields,
        })
    }

    /// How many instances hold at least one value that is still to convert, asked of the
    /// store by how each value starts: nothing is decrypted, and no key is needed.
    pub(crate) async fn pending(&self, tx: &TypeqlTransaction) -> TypeqlResult<u64> {
        if self.fields.is_empty() {
            return Ok(0);
        }
        let rows = tx.query(&self.pending_query()).await?.into_rows();
        count_of(&rows)
    }

    /// The count of the instances that own a value still to convert.
    fn pending_query(&self) -> Query {
        let label = self.label;
        let body = if let [field] = self.fields.as_slice() {
            format!(
                "match $e isa! {label}, has {} $a0; {}\nreduce $c = count;",
                field.sealed.attribute,
                self.to_convert("a0")
            )
        } else {
            let any: Vec<String> = self
                .fields
                .iter()
                .enumerate()
                .map(|(at, field)| {
                    let variable = format!("a{at}");
                    format!(
                        "{{ $e has {} ${variable}; {} }}",
                        field.sealed.attribute,
                        self.to_convert(&variable)
                    )
                })
                .collect();
            format!(
                "match $e isa! {label}; {};\nselect $e;\ndistinct;\nreduce $c = count;",
                any.join(" or ")
            )
        };
        Query::vetted(body)
    }

    /// The pattern that holds when the value in `$variable` is still to convert: no envelope
    /// on the way to ciphertext, an envelope on the way back. The pattern is a literal:
    /// TypeDB takes the regex of `like` as a literal only.
    fn to_convert(&self, variable: &str) -> String {
        let envelope = StringLiteral(SealedField::ENVELOPE);
        match self.way {
            Transition::Sealing => format!("not {{ ${variable} like {envelope}; }};"),
            Transition::Unsealing => format!("${variable} like {envelope};"),
        }
    }

    /// Converts every value still to convert, a field at a time, in batches as `options` cut
    /// them, with the keys of `pool`.
    ///
    /// # Errors
    /// [`TypeqlError::NoKeyManager`] when there is a field to convert and `pool` has no key
    /// manager, [`TypeqlError::Sealed`] when the manager does not hold the key a field is
    /// sealed under, or the backend's error.
    pub(crate) async fn convert(
        &self,
        pool: &TypeqlPool,
        options: &ResealOptions,
    ) -> TypeqlResult<ResealReport> {
        let mut report = ResealReport::new();
        let Some(first) = self.fields.first() else {
            report.mark_complete();
            return Ok(report);
        };
        let keys = pool.sealer().keys().ok_or(TypeqlError::NoKeyManager {
            entity: self.label,
            attribute: first.sealed.attribute,
        })?;
        self.keys_held(keys)?;
        let run = Run {
            pool,
            keys,
            options,
        };
        for field in &self.fields {
            if !self.convert_field(&run, field, &mut report).await? {
                return Ok(report);
            }
        }
        report.mark_complete();
        Ok(report)
    }

    /// Whether `keys` holds the key every field is sealed under, on the way to ciphertext. On
    /// the way back each envelope names its own.
    fn keys_held(&self, keys: &SharedKeyManager) -> TypeqlResult<()> {
        if self.way == Transition::Unsealing {
            return Ok(());
        }
        for field in &self.fields {
            let sealed = &field.sealed;
            keys.current_marker(sealed.key_id).map_err(|error| {
                TypeqlError::sealed(self.label, sealed.attribute, refusal_of(&error))
            })?;
        }
        Ok(())
    }

    /// Converts the values of one field, in the order of the instances' keys, and says
    /// whether it read them all: `false` when `options` stopped it first.
    async fn convert_field(
        &self,
        run: &Run<'_>,
        field: &Field,
        report: &mut ResealReport,
    ) -> TypeqlResult<bool> {
        let Run {
            pool,
            keys,
            options,
        } = *run;
        let mut after = None;
        loop {
            if !options.allows_another_batch(report.batches()) {
                return Ok(false);
            }
            let scan = self.scan_query(field, after.as_ref(), options.batch_size());
            let rows = pool
                .read(async |tx| Ok(tx.query(&scan).await?.into_rows()))
                .await?;
            let Some(last) = rows.last() else {
                return Ok(true);
            };
            after = Some(attribute_of(last, "k")?.1);
            let failed = report.failed();
            let rewrites = self.converted(keys, field, &rows, report)?;
            let rewritten = rewrite(pool, field.place, &rewrites).await?;
            let read = u64::try_from(rewrites.len()).unwrap_or(u64::MAX);
            report.record_rewritten(rewritten);
            report.record_skipped(read.saturating_sub(rewritten));
            report.record_batch();
            info!(
                entity = self.label,
                attribute = field.sealed.attribute,
                way = %self.way,
                batch = report.batches(),
                rewritten,
                skipped = read.saturating_sub(rewritten),
                failed = report.failed() - failed,
                "converted a batch of stored values in place"
            );
            if rows.len() < options.batch_size() {
                return Ok(true);
            }
        }
    }

    /// The values of `field` still to convert after the key `after`, at most `limit`, in key
    /// order: each instance's key in `$k` and its stored value in `$a`.
    fn scan_query(&self, field: &Field, after: Option<&Value>, limit: usize) -> Query {
        let cursor = if after.is_some() {
            format!(" $k > ${AFTER};")
        } else {
            String::new()
        };
        let Place {
            label,
            key,
            attribute,
        } = field.place;
        let query = Query::vetted(format!(
            "match $e isa! {label}, has {key} $k, has {attribute} $a; {}{cursor}\n\
             sort $k asc;\nlimit {limit};\nselect $k, $a;",
            self.to_convert("a")
        ));
        match after {
            Some(after) => query.bind(AFTER, after.clone()),
            None => query,
        }
    }

    /// The rows of a scan that converted, each with what it becomes; the others are counted
    /// in `report`.
    fn converted(
        &self,
        keys: &SharedKeyManager,
        field: &Field,
        rows: &[Row],
        report: &mut ResealReport,
    ) -> TypeqlResult<Vec<Rewrite>> {
        let mut rewrites = Vec::with_capacity(rows.len());
        for row in rows {
            let key = attribute_of(row, "k")?.1;
            let Value::String(old) = attribute_of(row, "a")?.1 else {
                return Err(TypeqlError::UnexpectedAnswer {
                    expected: "a value in transition that is a string",
                });
            };
            match self.outcome(keys, &field.sealed, &key, &old) {
                Outcome::Converted(new) => rewrites.push(Rewrite { key, old, new }),
                left => self.record_left(field, left, report),
            }
        }
        Ok(rewrites)
    }

    /// Reports a value of `field` that is left as it is, and why: `left` is what became of it.
    fn record_left(&self, field: &Field, left: Outcome, report: &mut ResealReport) {
        let why = match left {
            Outcome::Converted(_) => return,
            Outcome::NotHeld {
                key_id,
                key_version,
            } => {
                report.record_not_held(&key_id, key_version);
                format!(
                    "its envelope names the key `{key_id}` at version {key_version}, which is not held"
                )
            }
            Outcome::Refused(refusal) => {
                report.record_refused();
                refusal.to_string()
            }
        };
        warn!(
            entity = self.label,
            attribute = field.sealed.attribute,
            way = %self.way,
            why,
            "a stored value was not converted; it is left as it is"
        );
    }

    /// What `old`, stored under `field` for the instance keyed `key`, becomes.
    fn outcome(
        &self,
        keys: &SharedKeyManager,
        field: &SealedField,
        key: &Value,
        old: &str,
    ) -> Outcome {
        let parts = match bound(field, key) {
            Ok(parts) => parts,
            Err(refusal) => return Outcome::Refused(refusal),
        };
        let binding = RowBinding::new(field.owner, field.attribute, &parts);
        match self.way {
            Transition::Sealing => keys
                .encrypt_bytes(old.as_bytes(), field.key_id, &binding)
                .map_or_else(
                    |error| Outcome::Refused(refusal_of(&error)),
                    |sealed| Outcome::Converted(encode_envelope(&sealed)),
                ),
            Transition::Unsealing => opened(keys, &binding, old),
        }
    }
}

/// The plain text `envelope` opens to under `binding`.
fn opened(keys: &SharedKeyManager, binding: &RowBinding<'_>, envelope: &str) -> Outcome {
    let Ok(sealed) = decode_envelope::<EncryptedBytes>(envelope) else {
        return Outcome::Refused(SealRefusal::Envelope);
    };
    match keys.decrypt_bytes(&sealed, binding) {
        Ok(plaintext) => String::from_utf8(plaintext)
            .map_or(Outcome::Refused(SealRefusal::Envelope), Outcome::Converted),
        Err(error) => match refusal_of(&error) {
            SealRefusal::KeyNotHeld => Outcome::NotHeld {
                key_id: sealed.key_id().to_owned(),
                key_version: sealed.key_version(),
            },
            refusal => Outcome::Refused(refusal),
        },
    }
}

/// `field` of the type labelled `entity`, with where its values are stored.
fn ready(entity: &'static str, field: SealedField) -> TypeqlResult<Field> {
    let key = field
        .key
        .ok_or_else(|| TypeqlError::sealed(entity, field.attribute, SealRefusal::NoKey))?;
    Ok(Field {
        sealed: field,
        place: Place {
            label: checked(entity, entity)?,
            key: checked(entity, key)?,
            attribute: checked(entity, field.attribute)?,
        },
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use fundamental_encryption::KeyManager;

    use super::*;

    const SSN: SealedField = SealedField {
        owner: "person",
        attribute: "person-ssn",
        key: Some("person-id"),
        key_id: "pii",
    };

    const NOTES: SealedField = SealedField {
        owner: "person",
        attribute: "person-notes",
        key: Some("person-id"),
        key_id: "default",
    };

    fn keys() -> SharedKeyManager {
        let keys = KeyManager::builder()
            .with_local_key("pii", &[7; 32])
            .build()
            .expect("keys");
        Arc::new(keys)
    }

    /// The fields of a person, `SSN` and `NOTES` going `first` and `second`.
    fn converting(way: Transition, fields: &[(SealedField, Transition)]) -> Converting {
        let each = |visit: &mut dyn FnMut(&SealedField, Transition)| {
            for (field, going) in fields {
                visit(field, *going);
            }
        };
        Converting::of("person", each, way).expect("fields that are ready")
    }

    const ENVELOPE: &str = r#""^[{]\"ciphertext\":\"[A-Za-z0-9+/]+={0,2}\",\"key_id\":\"""#;

    #[test]
    fn only_the_fields_going_the_way_asked_for_are_converted() {
        let both = [(SSN, Transition::Sealing), (NOTES, Transition::Unsealing)];
        let sealing = converting(Transition::Sealing, &both);
        assert_eq!(sealing.fields.len(), 1);
        assert_eq!(sealing.fields[0].sealed, SSN);
        let unsealing = converting(Transition::Unsealing, &both);
        assert_eq!(unsealing.fields[0].sealed, NOTES);
        assert!(converting(Transition::Sealing, &[]).fields.is_empty());
    }

    #[test]
    fn what_is_still_plain_is_counted_by_what_is_no_envelope() {
        let query = converting(Transition::Sealing, &[(SSN, Transition::Sealing)]).pending_query();
        assert_eq!(
            query.body(),
            format!(
                "match $e isa! person, has person-ssn $a0; not {{ $a0 like {ENVELOPE}; }};\n\
                 reduce $c = count;"
            )
        );
        assert!(query.bindings().is_empty());
    }

    #[test]
    fn what_is_still_sealed_is_counted_by_what_is_an_envelope() {
        let both = [(SSN, Transition::Unsealing), (NOTES, Transition::Unsealing)];
        let query = converting(Transition::Unsealing, &both).pending_query();
        assert_eq!(
            query.body(),
            format!(
                "match $e isa! person; \
                 {{ $e has person-ssn $a0; $a0 like {ENVELOPE}; }} or \
                 {{ $e has person-notes $a1; $a1 like {ENVELOPE}; }};\n\
                 select $e;\ndistinct;\nreduce $c = count;"
            )
        );
    }

    #[test]
    fn a_scan_reads_a_batch_in_key_order_and_goes_on_after_the_last_key() {
        let sealing = converting(Transition::Sealing, &[(SSN, Transition::Sealing)]);
        let first = sealing.scan_query(&sealing.fields[0], None, 2);
        assert_eq!(
            first.body(),
            format!(
                "match $e isa! person, has person-id $k, has person-ssn $a; \
                 not {{ $a like {ENVELOPE}; }};\nsort $k asc;\nlimit 2;\nselect $k, $a;"
            )
        );
        let last = Value::String("p2".to_owned());
        let next = sealing.scan_query(&sealing.fields[0], Some(&last), 2);
        assert!(
            next.body().contains("; }; $k > $after;\n"),
            "{}",
            next.body()
        );
        assert_eq!(next.bindings(), [("after".to_owned(), last)]);
    }

    #[test]
    fn a_field_with_no_key_to_be_bound_to_is_refused() {
        let unkeyed = SealedField { key: None, ..SSN };
        let refused = Converting::of(
            "person",
            |visit| visit(&unkeyed, Transition::Sealing),
            Transition::Sealing,
        );
        assert!(matches!(
            refused,
            Err(TypeqlError::Sealed {
                refusal: SealRefusal::NoKey,
                ..
            })
        ));
    }

    #[test]
    fn a_plain_value_is_sealed_for_its_instance_and_opens_back_to_itself() {
        let keys = keys();
        let id = Value::String("ada".to_owned());
        let sealing = converting(Transition::Sealing, &[(SSN, Transition::Sealing)]);
        let Outcome::Converted(envelope) = sealing.outcome(&keys, &SSN, &id, "078-05-1120") else {
            panic!("the plain value is sealed");
        };
        assert!(SealedField::is_envelope(&envelope), "{envelope}");
        assert!(!envelope.contains("078"), "{envelope}");

        let unsealing = converting(Transition::Unsealing, &[(SSN, Transition::Unsealing)]);
        let back = unsealing.outcome(&keys, &SSN, &id, &envelope);
        assert!(matches!(&back, Outcome::Converted(plain) if plain == "078-05-1120"));
        // Sealed for `ada`, it does not open for another instance.
        let bob = Value::String("bob".to_owned());
        let moved = unsealing.outcome(&keys, &SSN, &bob, &envelope);
        assert!(matches!(moved, Outcome::Refused(SealRefusal::Decrypt)));
    }

    #[test]
    fn an_envelope_under_a_key_that_is_not_held_is_named_and_one_that_is_none_is_refused() {
        let keys = keys();
        let id = Value::String("ada".to_owned());
        let unsealing = converting(Transition::Unsealing, &[(SSN, Transition::Unsealing)]);
        let other = KeyManager::builder()
            .with_local_key("records", &[9; 32])
            .build()
            .expect("keys");
        let parts = bound(&SSN, &id).expect("a key");
        let binding = RowBinding::new("person", "person-ssn", &parts);
        let sealed = other
            .encrypt_bytes(b"078", "records", &binding)
            .expect("sealed");
        let not_held = unsealing.outcome(&keys, &SSN, &id, &encode_envelope(&sealed));
        assert!(
            matches!(&not_held, Outcome::NotHeld { key_id, key_version: 1 } if key_id == "records")
        );
        let truncated = r#"{"ciphertext":"aW5mbHVlbnph","key_id":"pii"}"#;
        let refused = unsealing.outcome(&keys, &SSN, &id, truncated);
        assert!(matches!(refused, Outcome::Refused(SealRefusal::Envelope)));
    }

    #[test]
    fn sealing_needs_a_manager_that_holds_the_fields_key_and_opening_does_not() {
        let sealing = converting(Transition::Sealing, &[(NOTES, Transition::Sealing)]);
        assert!(matches!(
            sealing.keys_held(&keys()),
            Err(TypeqlError::Sealed {
                refusal: SealRefusal::KeyNotHeld,
                ..
            })
        ));
        let unsealing = converting(Transition::Unsealing, &[(NOTES, Transition::Unsealing)]);
        assert!(unsealing.keys_held(&keys()).is_ok());
    }
}
