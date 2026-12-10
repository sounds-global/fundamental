//! Another record's page, at `/records/grace`: its name, loaded by the same island.

use fundamental::web::prelude::*;

use crate::RecordName;

/// The page at `/records/grace`.
pub fn page() -> impl IntoView {
    view! {
        <h1>"Another record"</h1>
        <RecordName record="grace".to_owned() />
    }
}
