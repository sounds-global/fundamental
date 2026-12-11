//! The navigator fixture's islands, in a crate of their own as an app's are.
//!
//! The fixture app renders them on the server, with the default `ssr` feature. Its real island
//! bundle is this crate compiled to wasm with the `hydrate` feature, by the framework's build
//! engine, as `fun build` compiles an app's islands crate.

#![forbid(unsafe_code)]

mod commands;
mod controls;
mod failing_island;
mod name_resource;
mod page_counter;
mod probe;
mod probe_frame;
mod record_name;
mod records;
mod run_probe;
mod shell_address;
mod shell_counter;
mod shell_section;
mod ticks;
// Compiled for the server only: the real bundle, the one wasm build, does not carry it. It is
// gated on the target, not on `hydrate`, so a native build with every feature on still has it
// for the fixture app to render.
#[cfg(not(target_arch = "wasm32"))]
mod unbundled_record_name;

pub use commands::Commands;
pub use controls::Controls;
pub use failing_island::FailingIsland;
pub use page_counter::PageCounter;
pub use probe::Probe;
pub use probe_frame::ProbeFrame;
pub use record_name::RecordName;
pub use records::RECORDS;
pub use run_probe::PROBE_PATH;
pub use shell_address::ShellAddress;
pub use shell_counter::ShellCounter;
pub use shell_section::ShellSection;
pub use ticks::Ticks;
#[cfg(not(target_arch = "wasm32"))]
pub use unbundled_record_name::UnbundledRecordName;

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
