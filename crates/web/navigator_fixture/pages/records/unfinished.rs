//! A record's page whose first load does not finish, at `/records/unfinished`: Ada's name in a
//! `RecordName` island, and again in an island the bundle does not carry, which never comes to
//! life and leaves the value serialised for it unread.

use fundamental::web::prelude::*;

use crate::{RecordName, UnbundledRecordName};

/// The page at `/records/unfinished`.
pub fn page() -> impl IntoView {
    view! {
        <h1>"A record, half alive"</h1>
        <RecordName record="ada".to_owned() />
        <UnbundledRecordName record="ada".to_owned() />
    }
}
