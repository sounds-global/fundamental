//! The messages a hub and a client exchange about a shared document, in the JSON envelope of
//! `fundamental_ws`: a [`ClientMessage`] is `{action, data}` with the sender's number as
//! `request_id` in its data, and a [`ServerMessage`] is an answer with that `request_id` and a
//! [`ReplyStatus`] at its top level, or a [`ServerPush`] of what others did as `{action, data}`.

mod client_message;
mod encoded_bytes;
mod reply_status;
mod server_message;
mod server_push;

pub use client_message::ClientMessage;
pub use encoded_bytes::{EncodedBytes, EncodedBytesError};
pub use reply_status::ReplyStatus;
pub use server_message::ServerMessage;
pub use server_push::ServerPush;
