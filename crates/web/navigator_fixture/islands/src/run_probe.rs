//! [`run_probe`]: what a probe island runs in the browser, said in the console, so a test sees
//! it run and sees it stop.

use fundamental::AnyError;
use fundamental::web::prelude::*;
use fundamental::web::use_query;
use leptos::logging::log;
#[cfg(feature = "hydrate")]
use leptos::logging::warn;
#[cfg(feature = "hydrate")]
use wasm_bindgen_futures::JsFuture;

use crate::Ticks;

/// Where a probe's query reads from; `?island=<name>` tells the probes' requests apart.
pub const PROBE_PATH: &str = "/probe";

/// Sets up, beneath the island starting now, what the island `name` runs in the browser:
///
/// - a clean-up, which logs `<name> cleaned up`;
/// - an effect reading the page's [`Ticks`], which logs `<name> saw tick <count>` each time
///   it runs;
/// - a query, which reads [`PROBE_PATH`]`?island=<name>` again after each write the page makes.
///
/// Nothing on the server, which renders the island once and runs none of it.
pub(crate) fn run_probe(name: &str) {
    if !cfg!(feature = "hydrate") {
        return;
    }
    let cleaned = name.to_owned();
    on_cleanup(move || log!("{cleaned} cleaned up"));

    Ticks::log_seen_by(name);

    let island = name.to_owned();
    let query = use_query!(move || read_probe(island.clone()));
    // Read, so the query has a reader that a write's refresh reaches.
    Effect::new(move |_| {
        query.track();
    });
}

/// Reads the probe's address for `island`; what it answers does not matter, only the request.
#[cfg(feature = "hydrate")]
async fn read_probe(island: String) -> Result<(), AnyError> {
    if let Some(window) = web_sys::window() {
        let reading = window.fetch_with_str(&format!("{PROBE_PATH}?island={island}"));
        // A failed read is no failure of the probe's: the request was made, which is all a
        // test counts. It is said, so it is not lost.
        if let Err(error) = JsFuture::from(reading).await {
            warn!("{island}'s probe read failed: {error:?}");
        }
    }
    Ok(())
}

/// The server never reads: a query runs only in the browser.
#[cfg(not(feature = "hydrate"))]
async fn read_probe(_island: String) -> Result<(), AnyError> {
    Ok(())
}
