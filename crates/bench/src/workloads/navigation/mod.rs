//! A page with nested layouts rendered as a navigation render, as a served page answers a
//! request that carries the navigation request header.

mod navigated;
mod navigation_render;

pub use navigated::Navigated;
pub use navigation_render::{NavigationRender, ROWS};
