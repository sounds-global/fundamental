//! A small app with real pages and layouts, served to the test browser for the navigator's tests.
//!
//! Its page tree is the generated one: `build.rs` runs the same pages build an app runs, over
//! `pages/`, and [`Fixture`] serves what it generated through the real router, with the real
//! navigator script and the real island bootstrap in every document.
//!
//! A test is served one of two island bundles, which it names as [`Islands`]:
//!
//! - **The stand-in**, with [`in_the_browser`]: the shape the bootstrap expects of a bundle and
//!   no wasm. It records on the page, in `window.__standIn.hydrated`, the name of each island it
//!   was asked to bring to life, in order. Most tests use it.
//! - **The real bundle**, with [`in_the_browser_with`] and [`Islands::Real`]: the islands crate
//!   in `islands/` compiled to wasm and bound by the framework's build engine, as `fun build`
//!   builds an app's, with the `wasm-bindgen` the workspace's lockfile names. It is for what
//!   only real islands prove. It is built once per test run into the target directory, before
//!   the test's browser starts, and needs the `wasm32-unknown-unknown` target and that
//!   `wasm-bindgen`; a missing one fails the test by name.
//!
//! The app today is a root layout (`pages/layout.rs`), whose shell is a sidebar with a link to
//! each section and the `ShellCounter` island, and its pages: `/` (`pages/index.rs`), titled
//! "Home", with the `PageCounter` island; `/second` (`pages/second.rs`), titled "Second", with
//! none; a nested layout, `pages/people/layout.rs`, a list beside the detail of `/people/ada` or
//! `/people/grace`; a layout under a captured segment, `pages/teams/[team]/layout.rs`, whose
//! header names the team, above `/teams/{team}`; `/links` (`pages/links.rs`), a link for each
//! click the navigator leaves to the browser and to `/plain` and `/apart`, two answers
//! `src/routes.rs` serves that end a navigation in a full page load (no navigation render, and
//! a slot of its own); `/inert` (`pages/inert.rs`), with an inline script that must never run;
//! `/filtered` (`pages/filtered.rs`), titled "Filtered", which shows its query string in its
//! `.query` paragraph, so a test reads which address its content belongs to; `/described` and
//! `/redescribed` (`pages/described.rs`, `pages/redescribed.rs`), linked to each other, whose
//! heads hold a value of every kind the head follows, each different, with markup ([`MARKUP`])
//! that must stay text, beside the stylesheet both link, `/heads.css`, and one only
//! `/redescribed` links, `/redescribed.css`, which `src/routes.rs` serves; two records,
//! `/records/ada` and `/records/grace` (`pages/records/`), each with a `RecordName` island whose
//! resource loads the record's name, which the server also answers at `/names/<record>`; and
//! `/records/unfinished`, Ada's again beside `UnbundledRecordName`, an island the real bundle
//! does not carry, so its first load leaves a serialised value unread; and `/records/failing`,
//! Ada's twice with `FailingIsland` between them, an island whose hydration throws, so the first
//! walk stops before the second name and leaves its serialised value unread; and `/disposal`
//! (`pages/disposal.rs`), with probe islands in a part a test disposes, and the `Controls`
//! island and the probe `after` outside it; `/slow` (`pages/slow/`), titled "Slow", linked
//! from the sidebar, whose loader holds its answer back until a test asks for [`LET_GO`]
//! (`src/let_go.rs`), which lets the fixture's own hold (`src/hold.rs`, the state its pages are
//! served over) go; `/long` and `/longer` (`pages/long.rs`, `pages/longer.rs`), each longer
//! than the window with a link to the other at its end (`#onward`); and a nested layout,
//! `pages/pane/layout.rs`, a fixed shell in which a sidebar of its own (`.pane-sidebar`) and the
//! content pane (`.pane`) each scroll and the window does not, around `/pane/one` and
//! `/pane/two`, each longer than the pane with a link to the other at its end (`#onward`). The
//! long pages and the pane's pages are each one call of `src/long_page.rs`, and link
//! `/scroll.css`, which `src/routes.rs` serves and which sets smooth scrolling on the window,
//! the sidebar and the pane. A probe says in the console what it runs and reads `/probe` with
//! its query; the bundle's hydration set-up gives every island the async defaults and the
//! page's `Ticks`.
//!
//! # Adding to it
//!
//! A later test that needs more of an app adds it here, and changes nothing in the harness
//! (`src/fixture.rs`, `src/in_the_browser.rs`, `src/open.rs`, `src/assert_no_console_error.rs`,
//! `src/reading/`, `src/islands.rs`, `src/bundle.rs`, `src/real_bundle.rs`, `src/unbuilt.rs`
//! and `src/stand_in.rs`):
//!
//! - **A page**: a file under `pages/` with a `pub fn page() -> impl IntoView`, at the address
//!   its path names (`pages/teams/[team]/index.rs` is `/teams/{team}`). It wears every
//!   `layout.rs` above it.
//! - **A layout**: a `layout.rs` beside the pages it wraps, with a
//!   `pub fn layout(children: impl IntoView + 'static) -> impl IntoView`.
//! - **A form**: a `<form>` in a page's view. What it posts to is a route of its own, added in
//!   `src/routes.rs` beside the generated pages.
//! - **An island**: an `#[island]` in a file of its own under `islands/src/`, named after it,
//!   never in `pages/`, and exported from `islands/src/lib.rs`. It is re-exported from this file
//!   for the pages to `use crate::…`, and its name and its render are added to
//!   `components` in `src/components.rs`, so the stand-in exports it; the real bundle has it by being built
//!   from that crate.
//! - **A test**: a file in `tests/` that calls [`in_the_browser`], or [`in_the_browser_with`]
//!   for the real bundle, with what a person does and sees, naming
//!   `fundamental_test_browser::Page` for its page. It opens a page with [`open`], which waits
//!   until its islands are live, and checks a clean console with [`assert_no_console_error`].
//!   It reads what a navigation showed with the helpers of `src/reading/`: [`follow`] a link
//!   and wait until the page [`shows`] its heading, within [`UNTIL_SHOWN`]; the page's [`path`]
//!   and [`title`]; the [`requests_since`] a point it took, and [`assert_no_document_since`]
//!   that point; and [`literal`] for a string in a script it runs. It takes the history Back or
//!   Forward with [`step`], which waits the same way. A helper only one test file needs stays in
//!   that file.
//!   Either bounds it by [`BUDGET`] and ends its
//!   server and its browser context whether it passes or not. Its binary is named in
//!   `.config/nextest.toml` in six places, beside `a_fixture_page_comes_to_life`, so no default
//!   run starts a browser and every run that does holds it to the `browsers` group: both forms
//!   of the `default-filter` of `[profile.default]` (`package(…) and binary(…)`, and
//!   `binary_id(…)`), the same two in `[profile.agent]`, and the `browsers` override of
//!   `[profile.default]` and of `[profile.ci]`. A binary with a test on the real bundle is also
//!   named in the `real-bundle` overrides of both, which give a cold build of the bundle its
//!   time.

#![forbid(unsafe_code)]

mod assert_no_console_error;
mod bundle;
mod components;
mod fixture;
mod hold;
mod in_the_browser;
mod islands;
mod let_go;
mod long_page;
mod open;
mod reading;
mod real_bundle;
mod routes;
mod stand_in;
mod unbuilt;

use fundamental_test_browser::Page;
use tracing::instrument;

pub use assert_no_console_error::assert_no_console_error;
pub use fixture::Fixture;
pub(crate) use fundamental_navigator_fixture_islands::{
    Controls, FailingIsland, PROBE_PATH, PageCounter, Probe, ProbeFrame, RecordName, ShellCounter,
    UnbundledRecordName,
};
pub use in_the_browser::{BUDGET, in_the_browser, in_the_browser_with};
pub use islands::Islands;
pub use let_go::LET_GO;
pub(crate) use long_page::long_page;
pub use open::open;
pub use reading::{
    UNTIL_SHOWN, assert_no_document_since, follow, literal, path, requests_since, shows, title,
};
pub(crate) use routes::SCROLL_STYLESHEET_PATH;

/// The state every page and route of the fixture is served over: the hold on `/slow`'s answers,
/// one per served fixture.
pub(crate) type PageState = hold::Hold;

/// What `/redescribed` writes in its description and its structured data: markup that would
/// run, were a head value ever read as HTML.
pub const MARKUP: &str = "</title><script>window.__ran = true;</script>";

/// Takes the history one `step` (`back` or `forward`), as the browser's button does, and waits
/// until the page's heading reads `heading`.
///
/// # Panics
/// When the history cannot be stepped, and when the heading does not read `heading` within
/// [`UNTIL_SHOWN`].
#[instrument(skip(page))]
pub async fn step(page: &Page, step: &str, heading: &str) {
    let _: bool = page
        .eval(&format!("(() => {{ history.{step}(); return true; }})()"))
        .await
        .expect("the history steps");
    shows(page, heading).await;
}

/// The routes generated from `pages/`.
mod pages {
    include!(concat!(env!("OUT_DIR"), "/pages.rs"));
}
