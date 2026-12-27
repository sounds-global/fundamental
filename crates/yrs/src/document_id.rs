//! [`DocumentId`]: which shared document.

use fundamental_macros::Identifier;
use uuid::Uuid;

/// The id of one shared document, chosen by the app that keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Identifier)]
pub struct DocumentId(Uuid);
