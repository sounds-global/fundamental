//! [`UnnamedIdentities`]: the identities of a hub that was given none.

use crate::hub::{DocumentIdentities, PresenceIdentity};
use fundamental_core::AnyError;

/// Shows everyone with an empty id, name and colour: what a hub does until
/// [`DocumentHubBuilder::identities`](crate::hub::DocumentHubBuilder::identities) is set.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnnamedIdentities;

impl<P: Send + Sync> DocumentIdentities<P> for UnnamedIdentities {
    async fn identity(&self, _principal: &P) -> Result<PresenceIdentity, AnyError> {
        Ok(PresenceIdentity::new("", "", ""))
    }
}

#[cfg(test)]
mod tests {
    use super::UnnamedIdentities;
    use crate::hub::{DocumentIdentities as _, PresenceIdentity};

    #[tokio::test]
    async fn everyone_is_shown_without_a_name() {
        let shown = UnnamedIdentities.identity(&"ada").await.expect("an answer");

        assert_eq!(shown, PresenceIdentity::new("", "", ""));
    }
}
