//! A record's page, at `/records/ada`: its name, loaded by an island.

use fundamental::web::prelude::*;

use crate::RecordName;

/// The page at `/records/ada`.
pub fn page() -> impl IntoView {
    view! {
        <h1>"A record"</h1>
        <RecordName record="ada".to_owned() />
    }
}
