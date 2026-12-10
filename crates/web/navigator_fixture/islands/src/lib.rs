//! The navigator fixture's islands, in a crate of their own as an app's are.
//!
//! The fixture app renders them on the server, with the default `ssr` feature. Its real island
//! bundle is this crate compiled to wasm with the `hydrate` feature, by the framework's build
//! engine, as `fun build` compiles an app's islands crate.

#![forbid(unsafe_code)]

mod controls;
mod page_counter;
mod probe;
mod probe_frame;
mod run_probe;
mod shell_counter;
mod ticks;

pub use controls::Controls;
pub use page_counter::PageCounter;
pub use probe::Probe;
pub use probe_frame::ProbeFrame;
pub use run_probe::PROBE_PATH;
pub use shell_counter::ShellCounter;
pub use ticks::Ticks;

#[cfg(feature = "hydrate")]
use fundamental::web::{AsyncDefaultsConfig, hydrate_with};
#[cfg(feature = "hydrate")]
use wasm_bindgen::prelude::wasm_bindgen;

/// Sets up the hydration context, as an app's hydration set-up does, with what every island
/// of the page shares: the async defaults, whose write count the page's queries read again
/// after, and the page's [`Ticks`]. The island bootstrap calls it before it hydrates an island.
#[cfg(feature = "hydrate")]
#[wasm_bindgen]
pub fn hydrate() {
    hydrate_with(|| {
        AsyncDefaultsConfig::default().provide();
        Ticks::provide();
    });
}
