//! A record's name, in an island the real bundle does not carry.

use fundamental::web::prelude::*;

use crate::name_resource::name_resource;

/// The name of the record `record`, as [`RecordName`](crate::RecordName) loads it, in an island
/// the bundle does not carry: compiled for the server only.
///
/// It stands for an island of the first page that never came to life (its bundle is from
/// another build, or its hydration failed), so the value serialised for it stays unread and
/// the browser's count of serialised data falls behind the server's.
#[island]
pub fn UnbundledRecordName(record: String) -> impl IntoView {
    let name = name_resource(record);
    view! {
        <Suspense>
            <p class="unbundled-record-name">{move || Suspend::new(async move { name.await })}</p>
        </Suspense>
    }
}
