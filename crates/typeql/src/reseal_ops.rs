//! Resealing: the stored envelopes of one type's encrypted fields, moved to the keys the fields
//! name today.
//!
//! One implementation for entities and relations: a type is its label and the
//! [`SealedField`]s its instances hold, and an instance is told by its key.

use fundamental_core::model::typeql::{
    SealRefusal, SealedField, StringLiteral, Value, check_label,
};
use fundamental_db::{ResealOptions, ResealReport};
use fundamental_encryption::{RowBinding, SealState, SharedKeyManager};
use tracing::{debug, info, warn};

use crate::entity_ops::{attribute_of, count_of};
use crate::sealer::{Sealer, bound, refusal_of};
use crate::{Query, Row, TypeqlError, TypeqlPool, TypeqlResult, TypeqlTransaction};

/// The variable an instance's key is bound to.
const ID: &str = "id";

/// The variable the envelope a rewrite replaces is bound to.
const OLD: &str = "o";

/// The variable the envelope a rewrite stores is bound to.
const NEW: &str = "n";

/// The variable the key the last batch ended at is bound to.
const AFTER: &str = "after";

/// The encrypted fields the instances of one type hold, and the keys they are resealed with.
pub(crate) struct Resealing {
    /// The label of the entity or relation type whose instances are read: exactly that type.
    label: &'static str,
    fields: Vec<Field>,
    /// `None` only with no field: nothing is read then.
    keys: Option<SharedKeyManager>,
}

/// One encrypted field, ready to be asked for.
struct Field {
    sealed: SealedField,
    /// The label of the attribute type that keys an instance.
    key: &'static str,
    /// The regex, as a TypeQL literal, that every envelope under the field's key id at its
    /// current version matches, and no other. A literal and not a bound value: TypeDB takes
    /// the regex of `like` as a literal only, and its `contains` ignores case, which would
    /// take the key `PII` for the key `pii`.
    current: String,
}

/// One stale value that opened, and what it is replaced with.
struct Rewrite {
    key: Value,
    old: String,
    new: String,
}

impl Resealing {
    /// The fields `each_sealed_field` hands out for the type labelled `label`, with the keys
    /// of `sealer`.
    ///
    /// # Errors
    /// [`TypeqlError::NoKeyManager`] when the type has an encrypted field and `sealer` no key
    /// manager; [`TypeqlError::Sealed`] when the manager does not hold a field's own key, or a
    /// field has no key to be bound to; [`TypeqlError::InvalidModel`] for a label TypeQL
    /// cannot name.
    pub(crate) fn of(
        label: &'static str,
        each_sealed_field: impl FnOnce(&mut dyn FnMut(&SealedField)),
        sealer: &Sealer,
    ) -> TypeqlResult<Self> {
        let mut sealed = Vec::new();
        each_sealed_field(&mut |field| sealed.push(*field));
        let Some(first) = sealed.first() else {
            return Ok(Self {
                label,
                fields: Vec::new(),
                keys: None,
            });
        };
        let keys = sealer.keys().ok_or(TypeqlError::NoKeyManager {
            entity: label,
            attribute: first.attribute,
        })?;
        let fields = sealed
            .into_iter()
            .map(|field| ready(label, field, keys))
            .collect::<TypeqlResult<_>>()?;
        Ok(Self {
            label: checked(label, label)?,
            fields,
            keys: Some(SharedKeyManager::clone(keys)),
        })
    }

    /// How many instances hold at least one value that is not under its field's current key,
    /// asked of the store by the envelopes' headers: nothing is decrypted.
    pub(crate) async fn stale(&self, tx: &TypeqlTransaction) -> TypeqlResult<u64> {
        if self.fields.is_empty() {
            return Ok(0);
        }
        let rows = tx.query(&self.stale_query()).await?.into_rows();
        count_of(&rows)
    }

    /// The count of the instances that own a value without its field's marker.
    fn stale_query(&self) -> Query {
        let label = self.label;
        let body = if let [field] = self.fields.as_slice() {
            format!(
                "match $e isa! {label}, has {} $a0; not {{ $a0 like {}; }};\n\
                 reduce $c = count;",
                field.sealed.attribute, field.current
            )
        } else {
            let any: Vec<String> = self
                .fields
                .iter()
                .enumerate()
                .map(|(at, field)| {
                    format!(
                        "{{ $e has {} $a{at}; not {{ $a{at} like {}; }}; }}",
                        field.sealed.attribute, field.current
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

    /// Rewrites every stale value, a field at a time, in batches as `options` cut them.
    pub(crate) async fn reseal(
        &self,
        pool: &TypeqlPool,
        options: &ResealOptions,
    ) -> TypeqlResult<ResealReport> {
        let mut report = ResealReport::new();
        for field in &self.fields {
            if !self.reseal_field(pool, field, options, &mut report).await? {
                return Ok(report);
            }
        }
        report.mark_complete();
        Ok(report)
    }

    /// Rewrites the stale values of one field, in the order of the instances' keys, and says
    /// whether it read them all: `false` when `options` stopped it first.
    async fn reseal_field(
        &self,
        pool: &TypeqlPool,
        field: &Field,
        options: &ResealOptions,
        report: &mut ResealReport,
    ) -> TypeqlResult<bool> {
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
            let rewrites = self.opened(field, &rows, report)?;
            let rewritten = self.rewrite(pool, field, &rewrites).await?;
            let read = u64::try_from(rewrites.len()).unwrap_or(u64::MAX);
            report.record_rewritten(rewritten);
            report.record_skipped(read.saturating_sub(rewritten));
            report.record_batch();
            info!(
                entity = self.label,
                attribute = field.sealed.attribute,
                batch = report.batches(),
                rewritten,
                skipped = read.saturating_sub(rewritten),
                failed = report.failed() - failed,
                "resealed a batch"
            );
            if rows.len() < options.batch_size() {
                return Ok(true);
            }
        }
    }

    /// The stale values of `field` after the key `after`, at most `limit`, in key order: each
    /// instance's key in `$k` and its stored envelope in `$a`.
    fn scan_query(&self, field: &Field, after: Option<&Value>, limit: usize) -> Query {
        let cursor = if after.is_some() {
            format!(" $k > ${AFTER};")
        } else {
            String::new()
        };
        let query = Query::vetted(format!(
            "match $e isa! {}, has {} $k, has {} $a; not {{ $a like {}; }};{cursor}\n\
             sort $k asc;\nlimit {limit};\nselect $k, $a;",
            self.label, field.key, field.sealed.attribute, field.current
        ));
        match after {
            Some(after) => query.bind(AFTER, after.clone()),
            None => query,
        }
    }

    /// The rows of a scan that opened, each sealed again; the others are counted in `report`.
    fn opened(
        &self,
        field: &Field,
        rows: &[Row],
        report: &mut ResealReport,
    ) -> TypeqlResult<Vec<Rewrite>> {
        let mut rewrites = Vec::with_capacity(rows.len());
        for row in rows {
            let key = attribute_of(row, "k")?.1;
            let Value::String(old) = attribute_of(row, "a")?.1 else {
                return Err(TypeqlError::UnexpectedAnswer {
                    expected: "a sealed value that is a string",
                });
            };
            if let Some(new) = self.resealed(field, &key, &old, report) {
                rewrites.push(Rewrite { key, old, new });
            }
        }
        Ok(rewrites)
    }

    /// `old` sealed again under the field's current key, for the instance keyed `key`; `None`
    /// when it is current after all, or was counted in `report` as not opened.
    fn resealed(
        &self,
        field: &Field,
        key: &Value,
        old: &str,
        report: &mut ResealReport,
    ) -> Option<String> {
        let keys = self.keys.as_ref()?;
        let sealed = &field.sealed;
        match keys.seal_state(sealed.key_id, old) {
            Ok(SealState::Stale) => {}
            Ok(SealState::NotHeld {
                key_id,
                key_version,
            }) => {
                warn!(
                    entity = self.label,
                    attribute = sealed.attribute,
                    key_id,
                    key_version,
                    "a stale value names a key that is not held; it is left as it is"
                );
                report.record_not_held(&key_id, key_version);
                return None;
            }
            Ok(_) => return None,
            Err(_) => {
                self.refused(field, SealRefusal::Envelope, report);
                return None;
            }
        }
        let parts = bound(sealed, key).ok()?;
        let binding = RowBinding::new(sealed.owner, sealed.attribute, &parts);
        match keys.reseal(sealed.key_id, old, &binding) {
            Ok(new) => Some(new),
            Err(error) => {
                self.refused(field, refusal_of(&error), report);
                None
            }
        }
    }

    /// Counts a value that did not open though its key is held.
    fn refused(&self, field: &Field, refusal: SealRefusal, report: &mut ResealReport) {
        warn!(
            entity = self.label,
            attribute = field.sealed.attribute,
            %refusal,
            "a stale value was not opened; it is left as it is"
        );
        report.record_refused();
    }

    /// Stores every one of `rewrites` whose old envelope is still the stored one, in one write
    /// transaction, and says how many that was.
    ///
    /// A conflict with a concurrent commit runs the batch again, on what is stored by then: a
    /// value that was changed meanwhile is no longer its old envelope, and is left alone.
    async fn rewrite(
        &self,
        pool: &TypeqlPool,
        field: &Field,
        rewrites: &[Rewrite],
    ) -> TypeqlResult<u64> {
        if rewrites.is_empty() {
            return Ok(0);
        }
        pool.transaction(async |tx| {
            let mut rewritten = 0_u64;
            for rewrite in rewrites {
                rewritten += u64::from(self.swap(tx, field, rewrite).await?);
            }
            Ok(rewritten)
        })
        .await
    }

    /// Replaces one stored envelope, if it is still the one that was read.
    async fn swap(
        &self,
        tx: &TypeqlTransaction,
        field: &Field,
        rewrite: &Rewrite,
    ) -> TypeqlResult<bool> {
        let held = format!(
            "match $e isa! {}, has {} == ${ID}, has {} $old; $old == ${OLD};",
            self.label, field.key, field.sealed.attribute
        );
        let still = Query::vetted(format!("{held}\nreduce $c = count;"))
            .bind(ID, rewrite.key.clone())
            .bind(OLD, Value::String(rewrite.old.clone()));
        if count_of(&tx.query(&still).await?.into_rows())? == 0 {
            debug!(
                entity = self.label,
                attribute = field.sealed.attribute,
                "a stale value was changed before its rewrite; it is left to that write"
            );
            return Ok(false);
        }
        let swap = Query::vetted(format!(
            "{held}\ndelete has $old of $e;\ninsert $e has {} == ${NEW};",
            field.sealed.attribute
        ))
        .bind(ID, rewrite.key.clone())
        .bind(OLD, Value::String(rewrite.old.clone()))
        .bind(NEW, Value::String(rewrite.new.clone()));
        tx.query(&swap).await?;
        Ok(true)
    }
}

/// `field` of the type labelled `entity`, with the marker of its key as `keys` holds it.
fn ready(entity: &'static str, field: SealedField, keys: &SharedKeyManager) -> TypeqlResult<Field> {
    let refused = |refusal| TypeqlError::sealed(entity, field.attribute, refusal);
    let key = field.key.ok_or_else(|| refused(SealRefusal::NoKey))?;
    let marker = keys
        .current_marker(field.key_id)
        .map_err(|error| refused(refusal_of(&error)))?;
    checked(entity, field.attribute)?;
    Ok(Field {
        sealed: field,
        key: checked(entity, key)?,
        current: StringLiteral(&pattern_of(&marker)).to_string(),
    })
}

/// The regex a text matches exactly when it contains `marker`, whatever the case of the rest.
fn pattern_of(marker: &str) -> String {
    let mut pattern = String::with_capacity(marker.len() + 4);
    pattern.push_str(".*");
    for character in marker.chars() {
        if r"\.+*?()|[]{}^$#&-~".contains(character) {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern.push_str(".*");
    pattern
}

/// `label`, once it is known to be one TypeQL can name: it is about to be written into text.
fn checked(entity: &'static str, label: &'static str) -> TypeqlResult<&'static str> {
    check_label(label).map_err(|refusal| TypeqlError::InvalidModel {
        entity,
        reason: format!("`{label}` cannot be a label: {refusal}"),
    })?;
    Ok(label)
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

    fn sealer() -> Sealer {
        let keys = KeyManager::builder()
            .with_local_key("pii", &[7; 32])
            .with_local_key("default", &[8; 32])
            .build()
            .expect("keys");
        Sealer::with(Arc::new(keys))
    }

    fn resealing(fields: &'static [SealedField]) -> Resealing {
        Resealing::of("person", |visit| fields.iter().for_each(visit), &sealer())
            .expect("fields that are ready")
    }

    #[test]
    fn a_type_with_no_encrypted_field_needs_no_key_manager() {
        let none = Resealing::of("person", |_| {}, &Sealer::default()).expect("nothing to seal");
        assert!(none.fields.is_empty());
    }

    #[test]
    fn an_encrypted_field_needs_a_key_manager_that_holds_its_key() {
        let no_manager = Resealing::of("person", |visit| visit(&SSN), &Sealer::default());
        assert!(matches!(
            no_manager,
            Err(TypeqlError::NoKeyManager {
                entity: "person",
                attribute: "person-ssn"
            })
        ));

        let other = SealedField {
            key_id: "records",
            ..SSN
        };
        let not_held = Resealing::of("person", |visit| visit(&other), &sealer());
        assert!(matches!(
            not_held,
            Err(TypeqlError::Sealed {
                refusal: SealRefusal::KeyNotHeld,
                ..
            })
        ));
    }

    #[test]
    fn a_field_with_no_key_to_be_bound_to_is_refused() {
        let unkeyed = SealedField { key: None, ..SSN };
        let refused = Resealing::of("person", |visit| visit(&unkeyed), &sealer());
        assert!(matches!(
            refused,
            Err(TypeqlError::Sealed {
                refusal: SealRefusal::NoKey,
                ..
            })
        ));
    }

    #[test]
    fn the_stale_instances_of_one_field_are_counted_by_its_marker() {
        let query = resealing(&[SSN]).stale_query();
        assert_eq!(
            query.body(),
            "match $e isa! person, has person-ssn $a0; \
             not { $a0 like \".*\\\"key_id\\\":\\\"pii\\\",\\\"key_version\\\":1,.*\"; };\n\
             reduce $c = count;"
        );
        assert!(query.bindings().is_empty());
    }

    #[test]
    fn a_key_id_is_matched_as_it_is_spelled_and_not_as_a_regex() {
        assert_eq!(pattern_of("a.b-c"), r".*a\.b\-c.*");
        assert_eq!(pattern_of("\"key_id\":\"pii\","), ".*\"key_id\":\"pii\",.*");
    }

    #[test]
    fn an_instance_stale_in_several_fields_is_counted_once() {
        let query = resealing(&[SSN, NOTES]).stale_query();
        assert_eq!(
            query.body(),
            format!(
                "match $e isa! person; \
                 {{ $e has person-ssn $a0; not {{ $a0 like {}; }}; }} or \
                 {{ $e has person-notes $a1; not {{ $a1 like {}; }}; }};\n\
                 select $e;\ndistinct;\nreduce $c = count;",
                resealing(&[SSN]).fields[0].current,
                resealing(&[NOTES]).fields[0].current
            )
        );
    }

    #[test]
    fn a_scan_reads_a_batch_in_key_order_and_goes_on_after_the_last_key() {
        let resealing = resealing(&[SSN]);
        let first = resealing.scan_query(&resealing.fields[0], None, 2);
        assert_eq!(
            first.body(),
            format!(
                "match $e isa! person, has person-id $k, has person-ssn $a; \
                 not {{ $a like {}; }};\nsort $k asc;\nlimit 2;\nselect $k, $a;",
                resealing.fields[0].current
            )
        );

        let last = Value::String("p2".to_owned());
        let next = resealing.scan_query(&resealing.fields[0], Some(&last), 2);
        assert!(
            next.body().contains("; }; $k > $after;\n"),
            "{}",
            next.body()
        );
        assert_eq!(next.bindings(), [("after".to_owned(), last)]);
    }
}
