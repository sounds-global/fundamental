//! [`DocumentId`]: which shared document.

use fundamental_macros::Identifier;
#[cfg(feature = "wire")]
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The id of one shared document, chosen by the app that keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Identifier)]
#[cfg_attr(feature = "wire", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "wire", serde(transparent))]
pub struct DocumentId(Uuid);
