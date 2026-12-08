//! The start-up check for pending jobs stored under a kind the starting surface does not serve.

use std::collections::BTreeMap;

use fundamental_core::Error as _;
use fundamental_core::model::SqlModel;
use fundamental_db::DatabaseError;
use fundamental_sql::sqlx::Row as _;
use fundamental_sql::{SqlError, SqlPool};
use tracing::{error, instrument, warn};

use crate::{JobError, ScheduledJob};

/// Logs one error naming every kind outside `served` that has pending jobs, with how many each
/// has: jobs that wait unfired unless another app serves their kind.
///
/// Never fails. The report is advice about jobs other than the surface's own, so a count that
/// could not be read is logged as a warning and the surface starts either way; a database the
/// surface cannot use at all still shows in its drain.
#[instrument(name = "jobs.unserved_kinds", skip_all, fields(surface = surface))]
pub(crate) async fn report_unserved_kinds(
    surface: &'static str,
    pool: &SqlPool,
    served: &[&'static str],
) {
    let pending = match pending_by_kind(pool).await {
        Ok(pending) => pending,
        Err(error) => {
            warn!(
                surface,
                code = error.error_code(),
                %error,
                "pending jobs could not be counted by kind; kinds nothing serves go unreported"
            );
            return;
        }
    };
    let counts = unserved(pending, served);
    if counts.is_empty() {
        return;
    }
    error!(
        surface,
        ?counts,
        ?served,
        "pending jobs are stored under kinds this surface does not serve; they wait unfired \
         unless another app serves them"
    );
}

/// The counts of `pending` whose kind is not one of `served`.
fn unserved(mut pending: BTreeMap<String, i64>, served: &[&'static str]) -> BTreeMap<String, i64> {
    pending.retain(|kind, _| !served.contains(&kind.as_str()));
    pending
}

/// Every pending job, counted by the kind it is stored under.
///
/// The one read of the job table written as SQL: the model's query API counts the rows a query
/// matches (`RepositoryAggregate::count_where`) but cannot group that count by a column, and the
/// kinds to count are the ones this surface does not know. The table and its columns are still
/// taken from [`ScheduledJob`].
#[instrument(name = "jobs.pending_by_kind", skip_all)]
async fn pending_by_kind(pool: &SqlPool) -> Result<BTreeMap<String, i64>, JobError> {
    let statement = format!(
        "SELECT {kind} AS kind, count(*)::BIGINT AS pending FROM {table} \
         WHERE {fired_at} IS NULL GROUP BY {kind}",
        kind = ScheduledJob::KIND,
        table = <ScheduledJob as SqlModel>::TABLE,
        fired_at = ScheduledJob::FIRED_AT,
    );
    let rows = pool.fetch_all(&statement).await.map_err(unread)?;
    let mut pending = BTreeMap::new();
    for row in rows {
        let kind: String = row.try_get("kind").map_err(|e| unread(e.into()))?;
        let count: i64 = row.try_get("pending").map_err(|e| unread(e.into()))?;
        pending.insert(kind, count);
    }
    Ok(pending)
}

/// A failed read of the job table, classified as every other one is.
fn unread(error: SqlError) -> JobError {
    JobError::Store(DatabaseError::from(error)).about()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_kinds_outside_the_served_ones_are_unserved() {
        let pending = BTreeMap::from([
            ("hold.lapse".to_owned(), 3),
            ("bouwcheck.due".to_owned(), 2),
            ("reminder".to_owned(), 1),
        ]);

        let unserved = unserved(pending, &["hold.lapse", "pin.auto-close"]);

        assert_eq!(
            unserved,
            BTreeMap::from([("bouwcheck.due".to_owned(), 2), ("reminder".to_owned(), 1)])
        );
    }
}
