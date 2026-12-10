//! [`name_resource`]: the resource a record's name is loaded by, which every island that shows
//! a name builds the same way.
//!
//! In the browser it calls the server with the framework's own client, `call_action`, as a
//! `GET` of `/names/<record>`. The route behind it is a plain `Route::get` rather than an
//! `#[action]`, because the fixture's tests read which records a page asked for from the paths
//! of its requests, one path per record.

#[cfg(feature = "hydrate")]
use fundamental::web::call_action;
use fundamental::web::prelude::*;
#[cfg(feature = "hydrate")]
use send_wrapper::SendWrapper;
#[cfg(feature = "hydrate")]
use tracing::error;
#[cfg(not(feature = "hydrate"))]
use tracing::warn;

#[cfg(not(feature = "hydrate"))]
use crate::RECORDS;

/// The name of the record `record`, loaded by a resource.
///
/// On the server the resource reads the name itself, and its value is serialised into the
/// page. In the browser it is the island's own: the value serialised for it, or the server's
/// answer at `/names/<record>`.
pub(crate) fn name_resource(record: String) -> Resource<String> {
    Resource::new(move || record.clone(), load_name)
}

/// The server's own reading of the name.
#[cfg(not(feature = "hydrate"))]
async fn load_name(record: String) -> String {
    match RECORDS.iter().find(|(id, _)| *id == record) {
        Some((_, name)) => (*name).to_owned(),
        None => {
            warn!(
                record,
                "the fixture has no such record; its name is shown as unknown"
            );
            "Unknown".to_owned()
        }
    }
}

/// The browser's: the server's answer at `/names/<record>`.
#[cfg(feature = "hydrate")]
fn load_name(record: String) -> SendWrapper<impl Future<Output = String>> {
    SendWrapper::new(async move {
        match call_action::<_, String>("GET", &format!("/names/{record}"), &()).await {
            Ok(name) => name,
            Err(error) => {
                error!(record, %error, "the record's name did not load");
                format!("Failed: {error}")
            }
        }
    })
}
