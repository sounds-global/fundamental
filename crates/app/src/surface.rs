//! [`Surface`]: which surface of an app asks for its vault.

/// The surface of an app that asks for its vault, as the logs name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Surface {
    /// The SQL pools that lease their credential.
    Pools,
    /// The worker's NATS credential.
    #[cfg(any(feature = "worker", test))]
    Worker,
    /// The sync server's CQL store.
    #[cfg(any(feature = "sync", test))]
    Sync,
    /// The app's state, through [`Served::vault`](crate::Served::vault).
    State,
}

impl Surface {
    /// The name the logs carry in the `surface` field.
    ///
    /// The worker and the sync server are named as `[apps.<name>.worker]` and `[apps.<name>.sync]`
    /// declare them: their `WORKER` and `SYNC` constants are these names.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Pools => "pools",
            #[cfg(any(feature = "worker", test))]
            Self::Worker => "worker",
            #[cfg(any(feature = "sync", test))]
            Self::Sync => "sync",
            Self::State => "state",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_surface_is_named_as_the_logs_carry_it() {
        assert_eq!(Surface::Pools.as_str(), "pools");
        assert_eq!(Surface::Worker.as_str(), "worker");
        assert_eq!(Surface::Sync.as_str(), "sync");
        assert_eq!(Surface::State.as_str(), "state");
    }
}
