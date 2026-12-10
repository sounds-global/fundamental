//! A record's page whose first walk fails, at `/records/failing`: Ada's name in a `RecordName`
//! island, then an island whose hydration throws, then Ada's name again in a second
//! `RecordName`, which the walk never reaches and whose serialised value stays unread.

use fundamental::web::prelude::*;

use crate::{FailingIsland, RecordName};

/// The page at `/records/failing`.
pub fn page() -> impl IntoView {
    view! {
        <h1>"A record, failed on its way to life"</h1>
        <RecordName record="ada".to_owned() />
        <FailingIsland />
        <RecordName record="ada".to_owned() />
    }
}
