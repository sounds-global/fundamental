//! A small app with real pages and layouts, served to the test browser for the navigator's tests.
//!
//! Its page tree is the generated one: `build.rs` runs the same pages build an app runs, over
//! `pages/`, and [`Fixture`] serves what it generated through the real router, with the real
//! navigator script and the real island bootstrap in every document. The island bundle is a
//! stand-in with the shape the bootstrap expects of one and no wasm: it records on the page, in
//! `window.__standIn.hydrated`, the name of each island it was asked to bring to life, in order.
//!
//! The app today is a root layout (`pages/layout.rs`), whose shell is a sidebar with two links
//! and the [`ShellCounter`] island, and two pages: `/` (`pages/index.rs`), with the
//! [`PageCounter`] island, and `/second` (`pages/second.rs`), with none.
//!
//! # Adding to it
//!
//! A later test that needs more of an app adds it here, and changes nothing in the harness:
//!
//! - **A page**: a file under `pages/` with a `pub fn page() -> impl IntoView`, at the address
//!   its path names (`pages/teams/[team]/index.rs` is `/teams/{team}`). It wears every
//!   `layout.rs` above it.
//! - **A layout**: a `layout.rs` beside the pages it wraps, with a
//!   `pub fn layout(children: impl IntoView + 'static) -> impl IntoView`.
//! - **A form**: a `<form>` in a page's view. What it posts to is a route of its own, added in
//!   `Fixture`'s router beside the generated pages.
//! - **An island**: an `#[island]` in `src/islands.rs`, never in `pages/`, with its name and
//!   its render added to `islands::components`, so the stand-in exports it.
//! - **A test**: a file in `tests/` that calls [`in_the_browser`] with what a person does and
//!   sees, naming `fundamental_test_browser::Page` for its page. [`in_the_browser`] bounds it by
//!   [`BUDGET`] and ends its server and its browser context whether it passes or not. Its
//!   binary is added to the default profile's filter in `.config/nextest.toml`, and to the
//!   `browsers` group, beside the others, so a default run starts no browser.

mod fixture;
mod islands;
mod stand_in;

pub use fixture::{BUDGET, Fixture, in_the_browser};
pub use islands::{PageCounter, ShellCounter};

/// The routes generated from `pages/`.
mod pages {
    include!(concat!(env!("OUT_DIR"), "/pages.rs"));
}
