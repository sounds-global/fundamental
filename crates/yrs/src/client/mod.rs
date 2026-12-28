//! The client side of co-editing: a [`DocumentClient`] keeps the local document of one person,
//! sends what they change and keeps it until the hub has acknowledged it. It does no I/O: a
//! transport hands it the hub's messages and sends the ones it gives out. The app reads what
//! happened as [`DocumentEvent`]s from the client's [`DocumentEvents`], and whether its changes
//! are saved as a [`SaveState`]. [`serve`] is that transport on a connection of
//! `fundamental_ws_client`, the session its `keep_connected` reconnects for.

mod document_client;
mod document_event;
mod document_events;
mod save_state;
mod serve;

pub use document_client::DocumentClient;
pub use document_event::DocumentEvent;
pub use document_events::DocumentEvents;
pub use save_state::SaveState;
pub use serve::serve;
