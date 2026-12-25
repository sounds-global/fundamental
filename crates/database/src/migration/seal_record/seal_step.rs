//! [`SealStep`]: one table's move from the record a migrator kept to what its model declares.

use std::collections::BTreeSet;

use super::wording::{
    REBOUND_AGAIN, REBOUND_ELSEWHERE, became_encrypted, binding_changed, binding_misdeclared,
    no_longer_encrypted,
};
use super::{SealGuard, SealRecord, SealRefusal};
use crate::migration::{StoredAs, TableSchema};

/// What a migrator does about one table's encryption: the [`SealRecord`] to keep once the
/// [`SealGuard`]s it carries count nothing.
///
/// [`plan`](Self::plan) compares the record kept for a table with what its model declares
/// now, under the rules the SQL generator holds a snapshot to, and refuses what would leave a
/// stored value unread ([`SealRefusal`]):
///
/// - a stored column goes between plain and encrypted only through `sealing` or `unsealing`;
/// - the bound columns of a table with an encrypted column change only through a rebinding;
/// - the step out of a transition, or of a rebinding, is recorded only once no stored value
///   is left in its old form, which the guard counts.
///
/// A table with no record yet is **adopted**: what its model declares is recorded as what is
/// stored. A column it declares encrypted is guarded, so one that still holds plain text is
/// refused; nothing in the store says what the table was sealed to before, so its binding is
/// taken as declared.
///
/// ```
/// use fundamental_db::migration::{SealRecord, SealStep, TableColumn, TableSchema};
///
/// let column = |name: &str| TableColumn {
///     name: name.to_owned(),
///     data_type: "text".to_owned(),
///     nullable: true,
///     default: None,
///     primary_key: name == "id",
///     unique: false,
/// };
/// let mut plain = TableSchema::new("members");
/// plain.add_column(column("id"));
/// plain.add_column(column("email"));
/// let mut secret = plain.clone();
/// secret.seal_column("email");
/// secret.bind(&["id"]);
///
/// let recorded = SealRecord::of(&plain);
/// let refused = SealStep::plan(Some(&recorded), &secret, Some(&plain)).expect_err("refused");
/// assert!(refused.to_string().contains("mark the field `sealing`"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealStep {
    table: String,
    replaces: Option<SealRecord>,
    record: SealRecord,
    guards: Vec<SealGuard>,
}

impl SealStep {
    /// The step that takes a table from `recorded`, the record kept for it (`None` when it
    /// has none yet), to what `table`, its model's schema, declares. `live` is the table as
    /// the store holds it before this run's migrations, `None` when it does not exist yet: a
    /// column it lacks holds no value to convert.
    ///
    /// # Errors
    ///
    /// [`SealRefusal::Resealed`] for a stored column that changed whether it is encrypted in
    /// one step, and [`SealRefusal::Rebound`] for a binding that changed with no rebinding,
    /// or a rebinding changed or ended elsewhere than it was declared.
    pub fn plan(
        recorded: Option<&SealRecord>,
        table: &TableSchema,
        live: Option<&TableSchema>,
    ) -> Result<Self, SealRefusal> {
        let declared = SealRecord::of(table);
        let mut guards = Vec::new();
        let change = Change {
            table,
            live,
            has: &declared,
        };
        match recorded {
            Some(had) => {
                change.columns(had, &mut guards)?;
                change.binding(had, &mut guards)?;
            }
            None => change.adopted(&mut guards),
        }
        Ok(Self {
            table: table.name.clone(),
            replaces: recorded.cloned(),
            record: declared,
            guards,
        })
    }

    /// The table.
    #[must_use]
    pub fn table(&self) -> &str {
        &self.table
    }

    /// The record to keep once every guard counts nothing.
    #[must_use]
    pub const fn record(&self) -> &SealRecord {
        &self.record
    }

    /// The record it replaces; none for a table that had none.
    #[must_use]
    pub const fn replaces(&self) -> Option<&SealRecord> {
        self.replaces.as_ref()
    }

    /// What must count nothing before the record is kept.
    #[must_use]
    pub fn guards(&self) -> &[SealGuard] {
        &self.guards
    }

    /// Whether there is anything to record: the table has no record, or another than its
    /// model declares.
    #[must_use]
    pub fn is_pending(&self) -> bool {
        self.replaces.as_ref() != Some(&self.record)
    }
}

/// One table's declared record against what the store holds.
struct Change<'a> {
    table: &'a TableSchema,
    live: Option<&'a TableSchema>,
    has: &'a SealRecord,
}

impl Change<'_> {
    /// Whether the store holds `column` before this run, so it may hold values.
    fn is_stored(&self, column: &str) -> bool {
        self.live
            .is_some_and(|live| live.columns.contains_key(column))
    }

    fn resealed(&self, reason: String) -> SealRefusal {
        SealRefusal::Resealed {
            table: self.table.name.clone(),
            reason,
        }
    }

    fn rebound(&self, reason: String) -> SealRefusal {
        SealRefusal::Rebound {
            table: self.table.name.clone(),
            reason,
        }
    }

    /// A table with no record: each column declared encrypted that the store already holds
    /// must hold envelopes only.
    fn adopted(&self, guards: &mut Vec<SealGuard>) {
        let sealed = self
            .has
            .columns()
            .filter(|(column, stored)| *stored == StoredAs::Sealed && self.is_stored(column));
        guards.extend(sealed.map(|(column, _)| SealGuard::Adopted {
            column: column.to_owned(),
        }));
    }

    /// What each column holds now against what `had` recorded.
    fn columns(&self, had: &SealRecord, guards: &mut Vec<SealGuard>) -> Result<(), SealRefusal> {
        let names: BTreeSet<&str> = had
            .columns()
            .chain(self.has.columns())
            .map(|(column, _)| column)
            .collect();
        for column in names {
            let step = (had.stored_as(column), self.has.stored_as(column));
            // A column the store does not hold yet has no value to convert, and one the
            // model retired takes its values with it.
            let kept = self.table.columns.contains_key(column);
            if step.0 == step.1 || !self.is_stored(column) || !kept {
                continue;
            }
            let named = format!("column `{column}`");
            let column = column.to_owned();
            match step {
                (StoredAs::Plain, StoredAs::Sealed) => {
                    return Err(self.resealed(became_encrypted(&named)));
                }
                (StoredAs::Sealed, StoredAs::Plain) => {
                    return Err(self.resealed(no_longer_encrypted(&named)));
                }
                (_, StoredAs::Sealed) => guards.push(SealGuard::StillPlain { column }),
                (_, StoredAs::Plain) => guards.push(SealGuard::StillSealed { column }),
                (_, StoredAs::Sealing | StoredAs::Unsealing) => {}
            }
        }
        Ok(())
    }

    /// What the table's ciphertexts are sealed to now against what `had` recorded.
    fn binding(&self, had: &SealRecord, guards: &mut Vec<SealGuard>) -> Result<(), SealRefusal> {
        match (had.rebinding(), self.has.rebinding()) {
            (None, None) => self.bound_as_before(had),
            (None, Some(_)) => self.rebinding_entered(had),
            (Some(old), Some(new)) if old == new => Ok(()),
            (Some(_), Some(_)) => Err(self.rebound(REBOUND_AGAIN.to_owned())),
            (Some(id), None) => self.rebinding_ended(had, id, guards),
        }
    }

    /// Refuses a binding that changed with no rebinding declared.
    fn bound_as_before(&self, had: &SealRecord) -> Result<(), SealRefusal> {
        let (Some(had), Some(has)) = (had.bound(), self.has.bound()) else {
            return Ok(());
        };
        let left: Vec<&str> = had.difference(has).map(String::as_str).collect();
        // A column the store does not hold yet is null in every stored row, and a null is
        // no part of a binding.
        let entered: Vec<&str> = has
            .difference(had)
            .map(String::as_str)
            .filter(|column| self.is_stored(column))
            .collect();
        if left.is_empty() && entered.is_empty() {
            return Ok(());
        }
        Err(self.rebound(binding_changed(&left, &entered)))
    }

    /// The step into a rebinding: the model must say the rows were sealed to what they were.
    fn rebinding_entered(&self, had: &SealRecord) -> Result<(), SealRefusal> {
        match (had.bound(), self.has.bound_before()) {
            (Some(had), Some(before)) if had != before => {
                Err(self.rebound(binding_misdeclared(had, before)))
            }
            _ => Ok(()),
        }
    }

    /// The step out of a rebinding: guarded while a row is still sealed to the columns
    /// before.
    fn rebinding_ended(
        &self,
        had: &SealRecord,
        id: &str,
        guards: &mut Vec<SealGuard>,
    ) -> Result<(), SealRefusal> {
        if let (Some(had), Some(has)) = (had.bound(), self.has.bound())
            && had != has
        {
            return Err(self.rebound(REBOUND_ELSEWHERE.to_owned()));
        }
        let columns: Vec<String> = self
            .has
            .columns()
            .filter(|(column, _)| self.is_stored(column))
            .map(|(column, _)| column.to_owned())
            .collect();
        if !columns.is_empty() {
            guards.push(SealGuard::StillBound {
                id: id.to_owned(),
                columns,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;

    use super::SealStep;
    use crate::migration::{
        SealGuard, SealRecord, SealRefusal, StoredAs, TableColumn, TableSchema,
    };

    fn text(name: &str) -> TableColumn {
        TableColumn {
            name: name.to_owned(),
            data_type: "text".to_owned(),
            nullable: true,
            default: None,
            primary_key: name == "id",
            unique: false,
        }
    }

    /// The members: an id, a tenant, a region and an email, declared as `more` says.
    fn members(more: impl FnOnce(&mut TableSchema)) -> TableSchema {
        let mut table = TableSchema::new("members");
        for name in ["id", "tenant", "region", "email"] {
            table.add_column(text(name));
        }
        more(&mut table);
        table
    }

    fn plain() -> TableSchema {
        members(|_| {})
    }

    fn email(stored: StoredAs, bound: &[&str]) -> TableSchema {
        members(|table| {
            match stored {
                StoredAs::Sealed => table.seal_column("email"),
                other => table.store_as("email", other),
            }
            table.bind(bound);
        })
    }

    const ALL: &[&str] = &["id", "tenant", "region"];

    /// The step from `before`, recorded and stored, to `models`.
    fn step(before: &TableSchema, models: &TableSchema) -> Result<SealStep, SealRefusal> {
        SealStep::plan(Some(&SealRecord::of(before)), models, Some(before))
    }

    fn guards(before: &TableSchema, models: &TableSchema) -> Vec<SealGuard> {
        step(before, models).expect("a step").guards().to_vec()
    }

    fn column() -> String {
        "email".to_owned()
    }

    #[test]
    fn a_table_as_recorded_has_nothing_pending() {
        let sealed = email(StoredAs::Sealed, ALL);
        let same = step(&sealed, &sealed).expect("a step");
        assert!(!same.is_pending());
        assert!(same.guards().is_empty());
        assert_eq!(same.table(), "members");
        assert_eq!(same.replaces(), Some(same.record()));
    }

    #[test]
    fn a_stored_column_declared_encrypted_in_one_step_is_refused_with_the_route() {
        let refused = step(&plain(), &email(StoredAs::Sealed, ALL)).expect_err("refused");
        assert_eq!(refused.error_code(), "MIGRATE_030");
        let message = refused.to_string();
        assert!(
            message.starts_with("members: the models change whether"),
            "{message}"
        );
        assert!(
            message.contains("column `email` became encrypted"),
            "{message}"
        );
        assert!(message.contains("mark the field `sealing`"), "{message}");
    }

    #[test]
    fn a_stored_column_declared_plain_in_one_step_is_refused_with_the_route() {
        let refused = step(&email(StoredAs::Sealed, ALL), &plain()).expect_err("refused");
        assert_eq!(refused.error_code(), "MIGRATE_030");
        let message = refused.to_string();
        assert!(
            message.contains("column `email` is no longer encrypted"),
            "{message}"
        );
        assert!(message.contains("marked `unsealing`"), "{message}");
    }

    #[test]
    fn a_new_encrypted_column_and_a_retired_one_are_let_through() {
        let before = members(|table| {
            table.columns.remove("email");
        });
        let added = step(&before, &email(StoredAs::Sealed, ALL)).expect("added");
        assert!(added.is_pending() && added.guards().is_empty());

        let retired = step(&email(StoredAs::Sealed, ALL), &before).expect("retired");
        assert!(retired.is_pending() && retired.guards().is_empty());
    }

    #[test]
    fn a_transition_is_entered_freely_and_left_under_a_guard() {
        let sealing = email(StoredAs::Sealing, ALL);
        let unsealing = email(StoredAs::Unsealing, ALL);
        let sealed = email(StoredAs::Sealed, ALL);
        let bound = members(|table| table.bind(ALL));

        assert!(guards(&bound, &sealing).is_empty());
        assert!(guards(&sealed, &unsealing).is_empty());
        assert!(guards(&sealing, &unsealing).is_empty(), "turned back");
        assert_eq!(
            guards(&sealing, &sealed),
            [SealGuard::StillPlain { column: column() }]
        );
        assert_eq!(
            guards(&unsealing, &bound),
            [SealGuard::StillSealed { column: column() }]
        );
        assert_eq!(
            guards(&sealing, &bound),
            [SealGuard::StillSealed { column: column() }],
            "turned back to plain"
        );
        assert_eq!(
            guards(&unsealing, &sealed),
            [SealGuard::StillPlain { column: column() }]
        );
    }

    #[test]
    fn a_bound_column_that_leaves_or_enters_the_binding_is_refused_with_the_route() {
        let all = email(StoredAs::Sealed, ALL);
        let without = email(StoredAs::Sealed, &["id", "tenant"]);

        let left = step(&all, &without).expect_err("refused");
        assert_eq!(left.error_code(), "MIGRATE_033");
        let message = left.to_string();
        assert!(message.contains("no longer bound: `region`"), "{message}");
        assert!(
            message.contains("`#[model(unbound, rebinding)]`"),
            "{message}"
        );

        let entered = step(&without, &all).expect_err("refused").to_string();
        assert!(entered.contains("newly bound: `region`"), "{entered}");
    }

    #[test]
    fn a_retired_bound_column_is_refused_and_a_new_one_is_let_through() {
        let all = email(StoredAs::Sealed, ALL);
        let retired = members(|table| {
            table.columns.remove("region");
            table.seal_column("email");
            table.bind(&["id", "tenant"]);
        });
        let refused = step(&all, &retired).expect_err("refused").to_string();
        assert!(refused.contains("no longer bound: `region`"), "{refused}");

        // The store does not hold `region` yet: it is null in every stored row.
        let added = SealStep::plan(Some(&SealRecord::of(&retired)), &all, Some(&retired));
        assert!(added.expect("added").guards().is_empty());
    }

    #[test]
    fn a_rebinding_is_entered_as_declared_and_left_under_a_guard() {
        let all = email(StoredAs::Sealed, ALL);
        let leaving = members(|table| {
            table.seal_column("email");
            table.bind(&["id", "tenant"]);
            table.rebind_from(ALL);
        });
        let left = email(StoredAs::Sealed, &["id", "tenant"]);

        let entered = step(&all, &leaving).expect("entered");
        assert!(entered.is_pending() && entered.guards().is_empty());
        let id = entered.record().rebinding().expect("an id").to_owned();

        assert_eq!(
            guards(&leaving, &left),
            [SealGuard::StillBound {
                id,
                columns: vec![column()],
            }]
        );
    }

    #[test]
    fn a_rebinding_misdeclared_changed_or_ended_elsewhere_is_refused() {
        let all = email(StoredAs::Sealed, ALL);
        let leaving = |bound: &'static [&'static str], before: &'static [&'static str]| {
            members(|table| {
                table.seal_column("email");
                table.bind(bound);
                table.rebind_from(before);
            })
        };
        let declared = leaving(&["id", "tenant"], ALL);

        let misdeclared = step(&all, &leaving(&["id"], &["id", "tenant"])).expect_err("refused");
        assert_eq!(misdeclared.error_code(), "MIGRATE_033");
        assert!(
            misdeclared
                .to_string()
                .contains("were sealed to `id`, `tenant` before")
        );

        let again = step(&declared, &leaving(&["id"], ALL)).expect_err("refused");
        assert!(
            again.to_string().contains("end the rebinding first"),
            "{again}"
        );

        let elsewhere = step(&declared, &email(StoredAs::Sealed, &["id"])).expect_err("refused");
        assert!(
            elsewhere.to_string().contains("other columns than"),
            "{elsewhere}"
        );
    }

    #[test]
    fn a_table_with_no_record_is_adopted_as_declared_with_its_encrypted_columns_guarded() {
        let sealed = email(StoredAs::Sealed, ALL);

        let adopted = SealStep::plan(None, &sealed, Some(&plain())).expect("adopted");
        assert!(adopted.is_pending());
        assert_eq!(adopted.replaces(), None);
        assert_eq!(adopted.record(), &SealRecord::of(&sealed));
        assert_eq!(adopted.guards(), [SealGuard::Adopted { column: column() }]);

        let created = SealStep::plan(None, &sealed, None).expect("created");
        assert!(created.is_pending() && created.guards().is_empty());

        let sealing = email(StoredAs::Sealing, ALL);
        let moving = SealStep::plan(None, &sealing, Some(&plain())).expect("adopted");
        assert!(
            moving.guards().is_empty(),
            "a column in transition holds either"
        );
    }
}
