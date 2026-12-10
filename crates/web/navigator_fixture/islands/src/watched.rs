//! [`watched`]: what a probe island runs in the browser, said in the console, so a test sees
//! it run and sees it stop.

use fundamental::AnyError;
use fundamental::web::prelude::*;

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
pub(crate) fn watched(name: &str) {
    if !cfg!(feature = "hydrate") {
        return;
    }
    let cleaned = name.to_owned();
    on_cleanup(move || leptos::logging::log!("{cleaned} cleaned up"));

    let ticks = Ticks::current();
    let seen = name.to_owned();
    Effect::new(move |_| {
        let tick = ticks.map_or(0, Ticks::get);
        leptos::logging::log!("{seen} saw tick {tick}");
    });

    let island = name.to_owned();
    let query = fundamental::web::use_query!(move || read(island.clone()));
    // Read, so the query has a reader that a write's refresh reaches.
    Effect::new(move |_| {
        query.track();
    });
}

/// Reads the probe's address for `island`; what it answers does not matter, only the request.
#[cfg(feature = "hydrate")]
async fn read(island: String) -> Result<(), AnyError> {
    if let Some(window) = web_sys::window() {
        let reading = window.fetch_with_str(&format!("{PROBE_PATH}?island={island}"));
        // A failed read is no failure of the probe's: the request was made, which is all a
        // test counts.
        let _answer = wasm_bindgen_futures::JsFuture::from(reading).await;
    }
    Ok(())
}

/// The server never reads: a query runs only in the browser.
#[cfg(not(feature = "hydrate"))]
async fn read(_island: String) -> Result<(), AnyError> {
    Ok(())
}
