//! The navigator fixture's islands, in a crate of their own as an app's are.
//!
//! The fixture app renders them on the server, with the default `ssr` feature. Its real island
//! bundle is this crate compiled to wasm with the `hydrate` feature, by the framework's build
//! engine, as `fun build` compiles an app's islands crate.

#![forbid(unsafe_code)]

mod failing_island;
mod name_resource;
mod page_counter;
mod record_name;
mod records;
mod shell_counter;
// Compiled for the server only: the real bundle does not carry it.
#[cfg(not(feature = "hydrate"))]
mod unbundled_record_name;

pub use failing_island::FailingIsland;
pub use page_counter::PageCounter;
pub use record_name::RecordName;
pub use records::RECORDS;
pub use shell_counter::ShellCounter;
#[cfg(not(feature = "hydrate"))]
pub use unbundled_record_name::UnbundledRecordName;

#[cfg(feature = "hydrate")]
use wasm_bindgen::prelude::wasm_bindgen;

/// Sets up the hydration context; the island bootstrap calls it before it hydrates an island.
#[cfg(feature = "hydrate")]
#[wasm_bindgen]
pub fn hydrate() {
    fundamental::web::hydrate();
}
