use fundamental_core::model::sql::SealedColumn;

use super::TableCheckConstraint;

/// What a `TEXT` column's values are, as the checks its table carries for it say: plain,
/// envelopes, or some of each while the column is converted where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoredAs {
    /// Plain values: the column carries no check of the framework's.
    Plain,
    /// Plain values becoming envelopes (`#[model(sealing)]`): reads take either, writes seal.
    Sealing,
    /// Envelopes only: the column carries its marker.
    Sealed,
    /// Envelopes becoming plain values (`#[model(unsealing)]`): reads take either, writes
    /// are plain.
    Unsealing,
}

impl StoredAs {
    /// What `column` holds, given whether a check of the name `has` is on its table.
    #[must_use]
    pub fn of(column: &str, has: impl Fn(&str) -> bool) -> Self {
        let column = SealedColumn::new(column);
        if has(&column.check_name()) {
            Self::Sealed
        } else if has(&column.sealing_name()) {
            Self::Sealing
        } else if has(&column.unsealing_name()) {
            Self::Unsealing
        } else {
            Self::Plain
        }
    }

    /// What the check `name` says of which column, or `None` for a check a model declares.
    #[must_use]
    pub fn of_check(name: &str) -> Option<(Self, &str)> {
        [
            (SealedColumn::PREFIX, Self::Sealed),
            (SealedColumn::SEALING_PREFIX, Self::Sealing),
            (SealedColumn::UNSEALING_PREFIX, Self::Unsealing),
        ]
        .into_iter()
        .find_map(|(prefix, stored)| Some((stored, name.strip_prefix(prefix)?)))
    }

    /// Whether the column holds plain values and envelopes at once.
    #[must_use]
    pub const fn in_transition(self) -> bool {
        matches!(self, Self::Sealing | Self::Unsealing)
    }

    /// The check that says so on `column`'s table; none for a plain column.
    #[must_use]
    pub fn check(self, column: &str) -> Option<TableCheckConstraint> {
        let marker = SealedColumn::new(column);
        let (name, expression) = match self {
            Self::Plain => return None,
            Self::Sealing => (marker.sealing_name(), marker.sealing_expression()),
            Self::Sealed => (marker.check_name(), marker.check_expression()),
            Self::Unsealing => (marker.unsealing_name(), marker.unsealing_expression()),
        };
        Some(TableCheckConstraint { name, expression })
    }

    /// Whether a column that holds this may come to hold `next` by one migration: anything
    /// but plain values declared envelopes, or envelopes declared plain, which only a
    /// transition between them makes true.
    #[must_use]
    pub fn may_become(self, next: Self) -> bool {
        !matches!(
            (self, next),
            (Self::Plain, Self::Sealed) | (Self::Sealed, Self::Plain)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::StoredAs;

    #[test]
    fn a_column_s_checks_say_what_it_holds() {
        for stored in [StoredAs::Sealing, StoredAs::Sealed, StoredAs::Unsealing] {
            let check = stored.check("email").expect("a check");
            assert_eq!(StoredAs::of("email", |name| name == check.name), stored);
            assert_eq!(StoredAs::of_check(&check.name), Some((stored, "email")));
        }
        assert_eq!(StoredAs::Plain.check("email"), None);
        assert_eq!(StoredAs::of("email", |_| false), StoredAs::Plain);
        assert_eq!(StoredAs::of_check("accounts_email"), None);
    }

    #[test]
    fn only_plain_and_sealed_never_become_each_other_directly() {
        let all = [
            StoredAs::Plain,
            StoredAs::Sealing,
            StoredAs::Sealed,
            StoredAs::Unsealing,
        ];
        for from in all {
            for to in all {
                let direct = !from.in_transition() && !to.in_transition() && from != to;
                assert_eq!(from.may_become(to), !direct, "{from:?} to {to:?}");
            }
        }
    }
}
