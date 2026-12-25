//! [`drop_stale_test_databases`]: the sweep of databases earlier runs left behind.

use std::time::Duration;

use crate::{DriverBackend, TypeqlConfig, TypeqlError, TypeqlResult};

/// How long the whole sweep may take before it stops and reports what it did.
const SWEEP_BUDGET: Duration = Duration::from_secs(60);

/// The most databases one sweep will remove.
///
/// A cap keeps a long-idle machine from spending minutes on cleanup; the shortfall is reported.
const SWEEP_LIMIT: usize = 32;

/// Removes test databases left behind by runs that never reached their teardown.
///
/// A database is removed only when its name carries `prefix` and sorts before
/// `minted_before`; the fixed-width stamp of an
/// [`EphemeralName`](fundamental_db::ephemeral::EphemeralName) makes that order chronological.
///
/// Returns how many databases were removed.
///
/// # Errors
/// A [`TypeqlError`] if the server cannot be reached or the listing fails. A database that
/// resists removal is reported on stderr, named, and the sweep continues.
pub async fn drop_stale_test_databases(
    config: &TypeqlConfig,
    prefix: &str,
    minted_before: &str,
) -> TypeqlResult<usize> {
    let backend = DriverBackend::connect(config).await?;
    let swept = tokio::time::timeout(SWEEP_BUDGET, async {
        let mut stale = stale_among(backend.database_names().await?, prefix, minted_before);
        let over_cap = stale.len().saturating_sub(SWEEP_LIMIT);
        stale.truncate(SWEEP_LIMIT);
        let mut removed = 0;
        for name in stale {
            match backend.drop_database(&name).await {
                Ok(()) => removed += 1,
                // Not fatal: another binary may have deleted it a moment ago.
                Err(error) => eprintln!("sweep: deleting the database {name} failed: {error:?}"),
            }
        }
        if over_cap > 0 {
            eprintln!(
                "sweep: removed {removed} stale test databases and stopped at the cap; \
                 {over_cap} remain and the next run will take them"
            );
        }
        Ok::<_, TypeqlError>(removed)
    })
    .await;

    match swept {
        Ok(result) => result,
        Err(_) => {
            eprintln!(
                "sweep: did not finish within {}s; stale test databases remain",
                SWEEP_BUDGET.as_secs()
            );
            Ok(0)
        }
    }
}

/// The names under `prefix` minted before `minted_before`, oldest first.
fn stale_among(names: Vec<String>, prefix: &str, minted_before: &str) -> Vec<String> {
    let mut stale: Vec<String> = names
        .into_iter()
        .filter(|name| name.starts_with(prefix) && name.as_str() < minted_before)
        .collect();
    stale.sort_unstable();
    stale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_names_under_the_prefix_are_stale() {
        let names = vec![
            "t_1700000000002_bbbbbbbbbbbbbbbb".to_owned(),
            "t_1700000000001_aaaaaaaaaaaaaaaa".to_owned(),
            "t_1900000000000_cccccccccccccccc".to_owned(),
            "library".to_owned(),
            "u_1700000000001_aaaaaaaaaaaaaaaa".to_owned(),
        ];
        assert_eq!(
            stale_among(names, "t_", "t_1800000000000_"),
            [
                "t_1700000000001_aaaaaaaaaaaaaaaa",
                "t_1700000000002_bbbbbbbbbbbbbbbb"
            ]
        );
    }
}
