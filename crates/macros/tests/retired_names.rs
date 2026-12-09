//! A mount list names the stored names its app retired on purpose, beside the markers it mounts.

use fundamental::core::AnyError;
use fundamental::jobs::{Fire, FiringJob, JobContext, JobMounts};

struct AppState;

/// Once `lapse_hold`; the name its pending jobs are stored under is kept.
#[fundamental::job(name = "lapse_hold")]
async fn expire_hold(
    _ctx: JobContext<'_, AppState>,
    _job: &FiringJob<ExpireHold>,
) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fundamental::mount_jobs! { ExpireHold, retired = ["send_reminder", "invoice.reminder"] }

#[test]
fn a_list_that_retires_names_mounts_its_markers_alone() {
    let mounts = register_jobs(JobMounts::new(AppState));
    assert_eq!(
        format!("{mounts:?}"),
        r#"JobMounts { jobs: ["lapse_hold"], .. }"#
    );
}
