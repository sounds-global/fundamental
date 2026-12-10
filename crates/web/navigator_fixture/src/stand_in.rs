//! The stand-in for the island bundle: a module that records what it is asked to hydrate, and
//! no wasm.

use crate::bundle::Bundle;
use crate::components::components;

/// The module, before the fixture's islands are appended.
const MODULE: &str = include_str!("stand_in.js");

/// The stand-in bundle: its module, with an export for each of the fixture's islands, and an
/// empty wasm.
///
/// # Panics
/// When an island's server render carries no component id, which every `#[island]` writes.
pub(crate) fn stand_in() -> Bundle {
    let exports: String = components()
        .into_iter()
        .map(|(name, id)| format!("export const {id} = island(\"{name}\");\n"))
        .collect();
    Bundle::new(format!("{MODULE}\n{exports}").into_bytes(), Vec::new())
}
