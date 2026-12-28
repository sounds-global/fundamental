use fundamental_config::{ConfigResult, FundamentalConfig};
use fundamental_core::secrets::SecretString;
use serde::Deserialize;

/// Where a Meilisearch engine is and the keys it is used with: the section `[meilisearch]` of
/// `fun.toml`.
///
/// ```rust
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// use fundamental_config::FundamentalConfig;
/// use fundamental_search::MeilisearchSettings;
///
/// let mut config = FundamentalConfig::default();
/// for (key, value) in [
///     ("address", "https://search.example.com"),
///     ("write_key", "a-key-for-writes"),
///     ("search_key", "a-key-for-searches"),
///     ("search_key_id", "0b1c2d3e-4f50-4a6b-8c7d-9e0f1a2b3c4d"),
/// ] {
///     config.custom.set(format!("meilisearch.{key}"), value.into());
/// }
/// let settings = MeilisearchSettings::from_config(&config)?;
/// assert_eq!(settings.address, "https://search.example.com");
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeilisearchSettings {
    /// Its address: `https`, or `http` when the host is a loopback address.
    pub address: String,
    /// The key for writes, which never leaves the server. It needs the actions
    /// `documents.*`, `indexes.*`, `settings.*` and `tasks.get`.
    pub write_key: SecretString,
    /// The key tenant keys are signed with. Give it the action `search` and no other: a tenant
    /// key can do what it can.
    pub search_key: SecretString,
    /// The `uid` of the search key.
    pub search_key_id: String,
}

impl MeilisearchSettings {
    /// The name of the section.
    pub const SECTION: &'static str = "meilisearch";

    /// Reads the section [`SECTION`](Self::SECTION) of `config`.
    ///
    /// # Errors
    ///
    /// The [`ConfigError`](fundamental_config::ConfigError) of a section that is missing, lacks a
    /// value or has one that is not known.
    pub fn from_config(config: &FundamentalConfig) -> ConfigResult<Self> {
        config.custom.section(Self::SECTION)
    }
}
