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
//!   was asked to bring to life, in order, and in `window.__standIn.steps` each island brought
//!   to life or disposed, in order, saying whether it was nested in another island and whether
//!   its element was in the page then. Its `FailingIsland` throws as it is brought to life. Most
//!   tests use it.
//! - **The real bundle**, with [`in_the_browser_with`] and [`Islands::Real`]: the islands crate
//!   in `islands/` compiled to wasm and bound by the framework's build engine, as `fun build`
//!   builds an app's, with the `wasm-bindgen` the workspace's lockfile names. It is for what
//!   only real islands prove. It is built once per test run into the target directory, before
//!   the test's browser starts, and needs the `wasm32-unknown-unknown` target and that
//!   `wasm-bindgen`; a missing one fails the test by name.
//!
//! The app today is a root layout (`pages/layout.rs`), whose shell is a top bar with a
//! breadcrumb and a count, and a sidebar with a link to each section, the active one marked
//! `aria-current`, the people's sub-menu while a person's page is open, an inbox link whose
//! badge shows the count, links to `/records/ada` and `/disposal`, and the `ShellCounter`
//! island, all rendered from the request's address.
//! In the people's and the teams' sections the top bar also holds the `ShellSection` island,
//! whose props name the section, and the probe `frame`, a `ProbeFrame` whose children name the
//! section; in the links' section the probe `links` stands where `ShellSection` stands in those.
//! Its pages: `/` (`pages/index.rs`), titled
//! "Home", with the `PageCounter` island; `/second` (`pages/second.rs`), titled "Second", with
//! none; a nested layout, `pages/people/layout.rs`, a list beside the detail of `/people/ada` or
//! `/people/grace`; a layout under a captured segment, `pages/teams/[team]/layout.rs`, whose
//! header names the team, above `/teams/{team}`; `/links` (`pages/links.rs`), a link for each
//! click the navigator leaves to the browser and to `/plain` and `/apart`, two answers
//! `src/routes.rs` serves that end a navigation in a full page load (no navigation render, and
//! a slot of its own); `/inert` (`pages/inert.rs`), with an inline script that must never run;
//! `/ready` (`pages/ready.rs`), titled "Ready", whose heading is followed by a link and then a
//! field with `autofocus`; `/closed` (`pages/closed.rs`), titled "Closed", whose `autofocus`
//! field is disabled; `/lowered` (`pages/lowered.rs`), titled "Lowered", whose heading comes
//! after lines enough to put it below the window; and `/untitled` (`pages/untitled.rs`),
//! content without a heading, all linked from `/links`;
//! `/list` (`pages/list.rs`), titled "List", a long list with a link that filters it to its first
//! half (`#filter`, which becomes `#clear`), a link to the address shown (`#again`), a text field
//! (`#search`) and a text area (`#notes`), which the filtered answer gives a value and a text of
//! its own, and, beside the list, the `PageCounter` island and a `ShellSection` island whose
//! props name the filter; `/filtered` (`pages/filtered.rs`), titled "Filtered", which shows its
//! query string in its `.query` paragraph, so a test reads which address its content belongs to;
//! `/search` (`pages/search.rs`), titled "Search", a `GET` form for each case the navigator takes
//! or leaves to the browser: a plain one, one with named submit buttons and a `formaction`, one
//! with a required field, one with a `target`, one to another origin, a `POST` one, and a
//! `<dialog>` holding a `GET` form and a `method="dialog"` one; they go to `/filtered`; `/post`
//! (`pages/post.rs`), titled "Post", a `POST` form for each case the navigator takes or leaves to
//! the browser, whose actions `src/routes.rs` serves: `/post/redirect` (a redirect to
//! `/second?from=post`), `/post/errors` (a refusal, which the error page shows again with the
//! form), `/post/fails` (a `500`), `/post/plain` (JSON, no navigation render) and
//! `/post/to-plain` (a redirect to `/plain`);
//! `/described` and
//! `/redescribed` (`pages/described.rs`, `pages/redescribed.rs`), linked to each other, whose
//! heads hold a value of every kind the head follows, each different, with markup ([`MARKUP`])
//! that must stay text, beside the stylesheet both link, `/heads.css`, which `src/routes.rs`
//! serves; `/styled` (`pages/styled.rs`), titled "Styled", with a stylesheet of its own,
//! `/styled.css`, which no other page links; two records, `/records/ada` and `/records/grace`
//! (`pages/records/`), each with a `RecordName` island whose
//! resource loads the record's name, which the server also answers at `/names/<record>`, Ada's
//! with links to Grace's and to `/records/failing`; and
//! `/records/unfinished`, Ada's again beside `UnbundledRecordName`, an island the real bundle
//! does not carry, so its first load leaves a serialised value unread; and `/records/failing`,
//! Ada's twice with `FailingIsland` between them, an island whose hydration throws, so the first
//! walk stops before the second name and leaves its serialised value unread; and `/disposal`
//! (`pages/disposal.rs`), with probe islands in a part a test disposes, and the `Controls`
//! island and the probe `after` outside it, and a link on to `/saving` (`pages/saving.rs`), the
//! `Controls` island and the probe `arrived`; `/slow` (`pages/slow/`), titled "Slow", linked
//! from the sidebar, whose loader holds its answer back until a test asks for [`LET_GO`]
//! (`src/let_go.rs`), which lets the fixture's own hold (`src/hold.rs`, the state its pages are
//! served over) go; `/long` and `/longer` (`pages/long.rs`,
//! `pages/longer.rs`), each longer than the window with a link to the other at its end
//! (`#onward`); and a nested layout, `pages/pane/layout.rs`, a fixed shell in which a sidebar of
//! its own (`.pane-sidebar`) and the content pane (`.pane`) each scroll and the window does not,
//! around `/pane/one` and `/pane/two`, each longer than the pane with a link to the other at its
//! end (`#onward`). The long pages and the pane's pages are each one call of `src/long_page.rs`:
//! their lines are in sections headed `#part-1` to `#part-4`, below links to a section of the
//! same page and of the other one, and to fragments of the other one that name nothing, hold
//! markup or hold a selector. They link `/scroll.css`, which `src/routes.rs` serves and which
//! sets smooth scrolling on the window, the sidebar and the pane, unless the person asked for
//! reduced motion, and a `scroll-padding-top` of 48 pixels on the window and the pane.
//! `src/scroller.rs` names what scrolls on them ([`WINDOW`], [`PANE`], [`SIDEBAR`]); [`offset`]
//! reads how far down one is, [`scroll`] scrolls it, [`scroll_to_the_link`] scrolls down to the
//! page's `#onward`, [`reduce_motion`] asks for reduced motion, and [`watch_frames`],
//! [`frames_showing`] and [`every_frame_at`] read where it was in each frame the page drew. A
//! probe says in the console what it runs and reads `/probe` with its query; the bundle's
//! hydration set-up gives every island the async defaults and the page's `Ticks`.
//!
//! Beside them, for the answers a navigation must not trust: `/guarded` and `/guarded/more`
//! (`pages/guarded/`), which a policy keeps to a signed-in reader, the one whose
//! [`SESSION_COOKIE`] holds [`READER`]; the gate (`pages/gate.rs`), headed "Sign in first", which
//! anyone else gets with a `401`; `/failing` (`pages/failing/`), whose loader always fails, so it
//! is answered with the error page (`pages/error.rs`), headed "Something went wrong"; the
//! not-found page (`pages/not_found.rs`), headed "Not found", for an address such as `/nowhere`;
//! and, in `src/routes.rs`, `/files/notes.txt`, a file of `served/` that is no page,
//! `/dutch`, a navigation render of the app's build in another language (`nl`),
//! `/redeployed`, a navigation render of another build of the app with an island in it,
//! `/not-html`, a navigation render that is not HTML, `/moved`, a redirect to
//! `/second?from=moved`, and `/away`, a redirect to `/second` on another origin (`localhost`
//! instead of `127.0.0.1`). `/links` links to each.
//!
//! A test runs the fixture as an app outside development, or, with [`in_development`], as an app
//! in development is served: its files read from disk and the development live reload mounted.
//!
//! # Adding to it
//!
//! A later test that needs more of an app adds it here, and changes nothing in the harness
//! (`src/fixture.rs`, `src/in_the_browser.rs`, `src/open.rs`, `src/until_live.rs`,
//! `src/reading/`, `src/probe.rs`, `src/mark.rs`, `src/marked.rs`, `src/mark_the_window.rs`,
//! `src/the_window_stayed.rs`, `src/stand_in_record.rs`,
//! `src/assert_no_console_error.rs`, `src/scroller.rs`, `src/offset.rs`, `src/scroll.rs`,
//! `src/scroll_to_the_link.rs`, `src/run.rs`,
//! `src/islands.rs`, `src/bundle.rs`, `src/real_bundle.rs`, `src/unbuilt.rs` and
//! `src/stand_in.rs`):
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
//!   until its islands are live; after a full page load it causes itself (a reload, Back from
//!   another site) it waits for the same with [`until_live`](until_live()). It checks a clean
//!   console with [`assert_no_console_error`]. It reads what a navigation showed with the
//!   helpers of `src/reading/`: [`follow`] a link and wait until the page [`shows`] its heading,
//!   within [`UNTIL_SHOWN`]; the page's [`path`] and [`title`]; the [`requests_since`] a point
//!   it took, and [`assert_no_document_since`] that point; the navigation requests it [`asked`]
//!   for an address, and [`until_asked`] they were made and answered; [`point_at`] a link to
//!   have its page fetched ahead; [`pause`] and, for what must not happen, [`quiet`]; and
//!   [`literal`] for a string in a script it runs. It takes the history Back or Forward with [`step`], which waits the same
//!   way. It marks a node with [`mark`](mark()) and checks with [`marked`](marked()) that it is
//!   still the same node; it marks the window with [`mark_the_window`](mark_the_window()) and
//!   checks with [`the_window_stayed`](the_window_stayed()) that a navigation swapped the
//!   content rather than loading the page whole. It reads what the stand-in recorded with
//!   [`stand_in_record`](stand_in_record()). It runs a statement for its effect with [`run`]. It
//!   watches the page with [`said`], [`reads`],
//!   [`until_said`] and [`until_read`]. It reads and sets how far down the window
//!   ([`WINDOW`]), the pane ([`PANE`]) or the pane's sidebar ([`SIDEBAR`]) is scrolled with
//!   [`offset`] and [`scroll`], and scrolls a long page's link into view, to click it, with
//!   [`scroll_to_the_link`]. A helper only one test file needs stays in that file.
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
mod every_frame_at;
mod fixture;
mod frames_showing;
mod hold;
mod in_the_browser;
mod islands;
mod let_go;
mod long_page;
mod mark;
mod mark_the_window;
mod marked;
mod offset;
mod open;
mod pause;
mod point_at;
mod probe;
mod quiet;
mod reading;
mod real_bundle;
mod reduce_motion;
mod routes;
mod run;
mod scroll;
mod scroll_to_the_link;
mod scroller;
mod sessions;
mod stand_in;
mod stand_in_record;
mod the_window_stayed;
mod unbuilt;
mod until_live;
mod watch_frames;

pub use assert_no_console_error::assert_no_console_error;
pub use every_frame_at::every_frame_at;
pub use fixture::Fixture;
pub use frames_showing::{FRAMES, frames_showing};
pub(crate) use fundamental_navigator_fixture_islands::{
    Commands, Controls, FailingIsland, PROBE_PATH, PageCounter, Probe, ProbeFrame, RecordName,
    ShellAddress, ShellCounter, ShellSection, UnbundledRecordName,
};
pub use in_the_browser::{BUDGET, in_development, in_the_browser, in_the_browser_with};
pub use islands::Islands;
pub use let_go::{LET_GO, let_go};
pub(crate) use long_page::long_page;
pub use mark::mark;
pub use mark_the_window::mark_the_window;
pub use marked::marked;
pub use offset::offset;
pub use open::open;
pub use pause::pause;
pub use point_at::point_at;
pub use probe::{reads, said, until_read, until_said};
pub use quiet::quiet;
pub use reading::{
    UNTIL_SHOWN, asked, assert_no_document_since, follow, literal, path, requests_since, shows,
    step, title, until_asked,
};
pub use reduce_motion::reduce_motion;
pub(crate) use routes::SCROLL_STYLESHEET_PATH;
pub use run::run;
pub use scroll::scroll;
pub use scroll_to_the_link::scroll_to_the_link;
pub use scroller::{PANE, SIDEBAR, Scroller, WINDOW};
pub use sessions::{READER, SESSION_COOKIE};
pub use stand_in_record::stand_in_record;
pub use the_window_stayed::the_window_stayed;
pub use until_live::until_live;
pub use watch_frames::watch_frames;

/// The state every page and route of the fixture is served over: the hold on `/slow`'s answers,
/// one per served fixture.
pub(crate) type PageState = hold::Hold;

/// What `/redescribed` writes in its description and its structured data: markup that would
/// run, were a head value ever read as HTML.
pub const MARKUP: &str = "</title><script>window.__ran = true;</script>";

/// The routes generated from `pages/`.
mod pages {
    include!(concat!(env!("OUT_DIR"), "/pages.rs"));
}
