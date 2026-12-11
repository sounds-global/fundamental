//! [`UNTIL_SHOWN`], how long a navigation has to show its page.

use std::time::Duration;

/// How long a navigation has to show its page: what [`shows`](crate::shows) waits, and what a
/// test waits for anything else a navigation brings.
pub const UNTIL_SHOWN: Duration = Duration::from_secs(15);
