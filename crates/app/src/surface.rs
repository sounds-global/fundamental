//! [`Surface`]: which surface of an app asks for its vault.

/// The surface of an app that asks for its vault, as the logs name it.
///
/// `Worker`, `Sync` and `TypeqlPools` are named only by the features that build those surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(all(feature = "worker", feature = "sync", feature = "typeql")),
    expect(
        dead_code,
        reason = "each of `Worker`, `Sync` and `TypeqlPools` is built only with its own feature"
    )
)]
pub(crate) enum Surface {
    /// The SQL pools that lease their credential.
    Pools,
    /// The TypeDB pools that lease their credential.
    TypeqlPools,
    /// The worker's NATS credential.
    Worker,
    /// The sync server's CQL store.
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
            Self::TypeqlPools => "typeql_pools",
            Self::Worker => "worker",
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
        assert_eq!(Surface::TypeqlPools.as_str(), "typeql_pools");
        assert_eq!(Surface::Worker.as_str(), "worker");
        assert_eq!(Surface::Sync.as_str(), "sync");
        assert_eq!(Surface::State.as_str(), "state");
    }
}
