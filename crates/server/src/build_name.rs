use std::borrow::Cow;
use std::fmt;
use std::sync::{Arc, LazyLock, OnceLock};

use fundamental_canonical::{ContextDigest, DigestContext};
use fundamental_core::asset::AssetAddresses;
use tracing::debug;

/// The number of digest bytes a build name keeps; written as hex, the name is twice as long.
const NAME_BYTES: usize = 8;

/// The digest context a build name is derived under, so it equals no other digest.
struct BuildNameContext;

impl DigestContext for BuildNameContext {
    const CONTEXT: &'static str = "fundamental server 2026-12-10 build name";
}

/// The name of an app's build: a short digest of the versions of the assets its router holds.
///
/// Two routers that hold the same asset versions have the same name, and changing the version of
/// any one asset changes it. The name is 16 lower-case hex characters, never a list of paths or
/// versions, and is derived only from what asset addresses already make public: no secret, no
/// host name and no time of build.
///
/// A router with no versioned assets is named [`BuildName::UNVERSIONED`], one fixed name shared
/// by every such router: there is nothing to tell its builds apart by.
///
/// ```
/// use fundamental_core::asset::AssetAddresses;
/// use fundamental_server::BuildName;
///
/// assert_eq!(BuildName::of(&AssetAddresses::default()), BuildName::UNVERSIONED);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BuildName(Cow<'static, str>);

impl BuildName {
    /// The name of a build whose router holds no versioned asset.
    pub const UNVERSIONED: Self = Self(Cow::Borrowed("unversioned"));

    /// The name of the build whose router holds `assets`.
    #[must_use]
    pub fn of(assets: &AssetAddresses) -> Self {
        if assets.is_empty() {
            debug!(
                name = Self::UNVERSIONED.as_str(),
                "the router holds no versioned asset, so its build gets the one fixed name"
            );
            return Self::UNVERSIONED;
        }
        let parts: Vec<&[u8]> = assets
            .iter()
            .flat_map(|(path, version)| [path.as_bytes(), version.as_str().as_bytes()])
            .collect();
        let digest = ContextDigest::<BuildNameContext>::derive(&parts);
        let name = digest
            .prefix::<NAME_BYTES>()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Self(Cow::Owned(name))
    }

    /// The name as written in a document's head and a response header.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BuildName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A router's asset addresses with the place for the build name worked out from them.
///
/// The two travel together in one `Arc`, so a request is handed both for one reference count
/// and the context it builds grows by nothing; the name is worked out by the first page that
/// asks and kept for every later request of the same router.
#[derive(Debug, Clone, Default)]
pub(crate) struct NamedAssets {
    addresses: Arc<AssetAddresses>,
    name: OnceLock<BuildName>,
}

impl NamedAssets {
    /// `addresses`, with a build name not yet worked out.
    pub(crate) fn new(addresses: Arc<AssetAddresses>) -> Self {
        Self {
            addresses,
            name: OnceLock::new(),
        }
    }

    /// The one set with no asset, shared: every context starts from it and costs one reference
    /// count for it, never an allocation that the router's own set replaces at once.
    pub(crate) fn empty() -> Arc<Self> {
        static EMPTY: LazyLock<Arc<NamedAssets>> = LazyLock::new(Arc::default);
        Arc::clone(&EMPTY)
    }

    /// The version of every asset, by path.
    pub(crate) fn addresses(&self) -> &Arc<AssetAddresses> {
        &self.addresses
    }

    /// The addresses to change; the name worked out from them so far is dropped.
    pub(crate) fn addresses_mut(&mut self) -> &mut AssetAddresses {
        self.name = OnceLock::new();
        Arc::make_mut(&mut self.addresses)
    }

    /// The build's name: worked out on the first call, then kept.
    pub(crate) fn build_name(&self) -> BuildName {
        self.name
            .get_or_init(|| BuildName::of(&self.addresses))
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fundamental_core::asset::AssetVersion;

    const FIRST: &str = "q83vEjRWeJCrze8SNFZ4kKvN7xI0VniQq83vEjRWeJA";
    const SECOND: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    fn assets(entries: &[(&str, &str)]) -> AssetAddresses {
        let mut assets = AssetAddresses::default();
        for (path, version) in entries {
            assets.insert(path, AssetVersion::parse(version).expect("a valid version"));
        }
        assets
    }

    #[test]
    fn the_same_asset_versions_give_the_same_name() {
        let one = assets(&[("/_f/app.css", FIRST), ("/_f/app.js", SECOND)]);
        let other = assets(&[("/_f/app.js", SECOND), ("/_f/app.css", FIRST)]);
        assert_eq!(BuildName::of(&one), BuildName::of(&other));
    }

    #[test]
    fn changing_any_one_version_changes_the_name() {
        let before = BuildName::of(&assets(&[("/_f/app.css", FIRST), ("/_f/app.js", FIRST)]));
        let css = BuildName::of(&assets(&[("/_f/app.css", SECOND), ("/_f/app.js", FIRST)]));
        let js = BuildName::of(&assets(&[("/_f/app.css", FIRST), ("/_f/app.js", SECOND)]));
        assert_ne!(before, css);
        assert_ne!(before, js);
        assert_ne!(css, js);
    }

    #[test]
    fn the_name_is_a_short_digest_and_not_a_list() {
        let name = BuildName::of(&assets(&[("/_f/app.css", FIRST)]));
        assert_eq!(name.as_str().len(), 2 * NAME_BYTES, "{name}");
        assert!(
            name.as_str()
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()),
            "{name}"
        );
        assert!(!name.as_str().contains("app"), "{name}");
        assert!(!name.as_str().contains(&FIRST[..8]), "{name}");
    }

    #[test]
    fn a_changed_address_drops_the_name_worked_out_before() {
        let mut named = NamedAssets::new(Arc::new(assets(&[("/_f/app.css", FIRST)])));
        let before = named.build_name();
        assert_eq!(before, BuildName::of(named.addresses()));
        named.addresses_mut().insert(
            "/_f/app.css",
            AssetVersion::parse(SECOND).expect("a valid version"),
        );
        assert_ne!(named.build_name(), before);
        assert_eq!(named.build_name(), BuildName::of(named.addresses()));
    }

    #[test]
    fn a_router_with_no_versioned_assets_has_the_one_fixed_name() {
        assert_eq!(
            BuildName::of(&AssetAddresses::default()),
            BuildName::UNVERSIONED
        );
        assert_eq!(BuildName::UNVERSIONED.to_string(), "unversioned");
        assert_ne!(
            BuildName::of(&assets(&[("/_f/app.css", FIRST)])),
            BuildName::UNVERSIONED
        );
    }
}
