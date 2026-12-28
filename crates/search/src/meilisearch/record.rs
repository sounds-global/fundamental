//! A document as the engine holds it, and filters as it reads them.
//!
//! The fields and filters of a document are attributes of their own names; the attributes that
//! start with `_`, which no field does, are the adapter's.

use crate::{FilterValue, SearchDocument, SearchError, SearchFilter, SearchKind, TenantId};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use serde_json::{Map, Value};

/// The primary key: the document's id in the characters the engine allows.
pub(super) const KEY: &str = "_key";
/// What a tenant key filters on.
pub(super) const TENANT_HASH: &str = "_tenant_hash";
const TENANT: &str = "_tenant";
/// Microseconds since the Unix epoch, as is every moment.
pub(super) const UPDATED_AT: &str = "_updated_at";

/// The id as the engine's primary key. Every id is encoded, so no two share a key.
pub(super) fn encode_id(id: &str) -> String {
    URL_SAFE_NO_PAD.encode(id)
}

fn decode_id(key: &str) -> Option<String> {
    String::from_utf8(URL_SAFE_NO_PAD.decode(key).ok()?).ok()
}

/// The id whose primary key is `key`.
pub(super) fn read_id(key: &str) -> Result<String, SearchError> {
    decode_id(key).ok_or_else(|| SearchError::UnreadableAnswer {
        problem: "a primary key is not an encoded id".to_owned(),
    })
}

/// The filter that keeps the documents of `tenant`.
///
/// On a hash, since the engine compares texts without letter case and only their first bytes.
pub(super) fn tenant_filter(tenant: &TenantId) -> String {
    format!("{TENANT_HASH} = {}", quoted(&tenant_hash(tenant)))
}

fn tenant_hash(tenant: &TenantId) -> String {
    blake3::hash(tenant.as_str().as_bytes())
        .to_hex()
        .to_string()
}

pub(super) fn from_document(document: &SearchDocument) -> Value {
    let fields = document
        .fields
        .iter()
        .map(|(field, text)| (field.clone(), text.as_str().into()));
    let filters = document.filters.iter().map(|(field, value)| {
        let value = match value {
            FilterValue::Text(text) => text.as_str().into(),
            FilterValue::Moment(moment) => moment.timestamp_micros().into(),
        };
        (field.clone(), value)
    });
    let own = [
        (KEY, encode_id(&document.id).into()),
        (TENANT, document.tenant.as_str().into()),
        (TENANT_HASH, tenant_hash(&document.tenant).into()),
        (UPDATED_AT, document.updated_at.timestamp_micros().into()),
    ]
    .map(|(name, value)| (name.to_owned(), value));
    Value::Object(fields.chain(filters).chain(own).collect())
}

/// The document of `kind` that `record` holds.
pub(super) fn to_document(
    kind: &SearchKind,
    record: &Map<String, Value>,
) -> Result<SearchDocument, SearchError> {
    let parse = || {
        let id = decode_id(record.get(KEY)?.as_str()?)?;
        let tenant = TenantId::new(record.get(TENANT)?.as_str()?);
        let updated_at = moment(record.get(UPDATED_AT)?)?;
        let mut document = SearchDocument::new(kind.name(), id, tenant, updated_at);
        for field in kind.search_fields() {
            if let Some(text) = record.get(field) {
                document = document.with_field(field, text.as_str()?);
            }
        }
        for field in kind.filter_fields() {
            let value = match record.get(field) {
                None => continue,
                Some(Value::String(text)) => FilterValue::Text(text.clone()),
                Some(value) => FilterValue::Moment(moment(value)?),
            };
            document = document.with_filter(field, value);
        }
        Some(document)
    };
    parse().ok_or_else(|| SearchError::UnreadableAnswer {
        problem: "a hit is not a document of its kind".to_owned(),
    })
}

fn moment(value: &Value) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp_micros(value.as_i64()?)
}

/// `filter` in the engine's filter syntax. Its field is a declared one, whose name needs no quotes.
pub(super) fn filter_expression(filter: &SearchFilter) -> String {
    let field = filter.field();
    match filter {
        SearchFilter::Equals { value, .. } => format!("{field} = {}", literal(value)),
        SearchFilter::OneOf { values, .. } => {
            let values: Vec<String> = values.iter().map(literal).collect();
            format!("{field} IN [{}]", values.join(", "))
        }
        SearchFilter::AtOrAfter { moment, .. } => {
            format!("{field} >= {}", moment.timestamp_micros())
        }
    }
}

fn literal(value: &FilterValue) -> String {
    match value {
        FilterValue::Text(text) => quoted(text),
        FilterValue::Moment(moment) => moment.timestamp_micros().to_string(),
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::{decode_id, encode_id, filter_expression, from_document, to_document};
    use crate::{SearchDocument, SearchError, SearchFilter, SearchKind, TenantId};
    use chrono::{DateTime, TimeDelta};
    use serde_json::Value;

    #[test]
    fn an_id_is_sent_only_in_characters_the_engine_allows() {
        for id in ["plain-1", "år/1 ? \"x\"", "a b", ""] {
            let key = encode_id(id);
            assert!(
                key.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
                "{key}"
            );
            assert_eq!(decode_id(&key).as_deref(), Some(id));
        }
    }

    #[test]
    fn a_text_cannot_leave_the_quotes_of_its_filter() {
        for (text, expression) in [
            (
                r#"x" OR status != "x"#,
                r#"status = "x\" OR status != \"x""#,
            ),
            (r#"x\" OR a = "b"#, r#"status = "x\\\" OR a = \"b""#),
        ] {
            assert_eq!(
                filter_expression(&SearchFilter::equals("status", text)),
                expression
            );
        }
    }

    #[test]
    fn a_record_reads_back_as_the_document_and_one_of_another_shape_is_refused() {
        let kind = SearchKind::new("article", ["title", "body"])
            .and_then(|kind| kind.with_filter_fields(["status", "due"]))
            .expect("a kind");
        let at = DateTime::UNIX_EPOCH + TimeDelta::microseconds(1_798_486_610_000_001);
        let document = SearchDocument::new("article", "å 1", TenantId::new("Acme"), at)
            .with_field("title", "A lantern")
            .with_filter("status", "open")
            .with_filter("due", at);
        let Value::Object(record) = from_document(&document) else {
            panic!("a record is an object");
        };
        assert_eq!(to_document(&kind, &record).expect("read"), document);

        for (name, value) in [
            ("title", 1.into()),
            ("due", Value::Null),
            ("_key", "%".into()),
        ] {
            let mut broken = record.clone();
            broken.insert(name.to_owned(), value);
            assert!(matches!(
                to_document(&kind, &broken),
                Err(SearchError::UnreadableAnswer { .. })
            ));
        }
    }
}
