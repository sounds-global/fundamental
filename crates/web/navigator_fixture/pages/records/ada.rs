//! A record's page, at `/records/ada`: its name, loaded by an island, and links to the other
//! record pages.

use fundamental::web::prelude::*;

use crate::RecordName;

/// The page at `/records/ada`.
pub fn page() -> impl IntoView {
    view! {
        <h1>"A record"</h1>
        <RecordName record="ada".to_owned() />
        <ul class="records">
            <li><a href="/records/grace">"Grace's record"</a></li>
            <li><a href="/records/failing">"A record that fails to start"</a></li>
        </ul>
    }
}
