//! The navigator fixture's islands, in a crate of their own as an app's are.
//!
//! The fixture app renders them on the server, with the default `ssr` feature. Its real island
//! bundle is this crate compiled to wasm with the `hydrate` feature, by the framework's build
//! engine, as `fun build` compiles an app's islands crate.

#![forbid(unsafe_code)]

mod page_counter;
mod record_name;
mod shell_counter;

pub use page_counter::PageCounter;
#[cfg(not(feature = "hydrate"))]
pub use record_name::UnbundledRecordName;
pub use record_name::{RecordName, record_name};
pub use shell_counter::ShellCounter;

#[cfg(feature = "hydrate")]
use wasm_bindgen::prelude::wasm_bindgen;

/// Sets up the hydration context; the island bootstrap calls it before it hydrates an island.
#[cfg(feature = "hydrate")]
#[wasm_bindgen]
pub fn hydrate() {
    fundamental::web::hydrate();
}
