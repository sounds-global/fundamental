use super::record::tenant_filter;
use crate::{SearchError, TenantId, TenantKey};
use chrono::{DateTime, Utc};
use fundamental_core::secrets::SecretString;
use jsonwebtoken::dangerous::insecure_decode;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The last second of the year 9999, past which the engine reads no moment.
const LAST_SECOND: i64 = 253_402_300_799;

/// The payload of a Meilisearch tenant token.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Payload<'a> {
    api_key_uid: &'a str,
    exp: i64,
    search_rules: BTreeMap<&'a str, Rule<'a>>,
}

#[derive(Serialize)]
struct Rule<'a> {
    filter: &'a str,
}

#[derive(Deserialize)]
struct Expiry {
    exp: i64,
}

/// A token that finds the documents of `tenant` in the indexes `kinds` until `expires_at`.
pub(super) fn sign<'a>(
    search_key: &SecretString,
    search_key_id: &str,
    tenant: &TenantId,
    kinds: impl Iterator<Item = &'a String>,
    expires_at: DateTime<Utc>,
) -> Result<TenantKey, SearchError> {
    let filter = tenant_filter(tenant);
    let payload = Payload {
        api_key_uid: search_key_id,
        exp: expires_at.timestamp().min(LAST_SECOND),
        search_rules: kinds
            .map(|kind| (kind.as_str(), Rule { filter: &filter }))
            .collect(),
    };
    let secret = EncodingKey::from_secret(search_key.expose().as_bytes());
    encode(&Header::new(Algorithm::HS256), &payload, &secret)
        .map(|token| TenantKey::new(SecretString::new(token)))
        .map_err(|_| SearchError::InvalidSettings {
            problem: "the search key cannot sign a tenant key",
        })
}

/// Whether a key the engine refused says itself that it is over, as the engine has one code for
/// every refusal. What it says is not verified, so this only names the refusal.
pub(super) fn is_over(key: &TenantKey, now: DateTime<Utc>) -> bool {
    insecure_decode::<Expiry>(key.value().expose())
        .is_ok_and(|token| token.claims.exp <= now.timestamp())
}
