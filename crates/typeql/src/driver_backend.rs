//! [`DriverBackend`]: the [`Backend`] over the official TypeDB driver.
//!
//! The only module of this crate that names `typedb_driver`.

use std::sync::Arc;

use async_trait::async_trait;
use fundamental_core::model::typeql::Value;
use futures::TryStreamExt as _;
use tracing::{debug, instrument, warn};
use typedb_driver::answer::{ConceptDocument, ConceptRow, QueryAnswer};
use typedb_driver::concept::value::TimeZone;
use typedb_driver::concept::{Concept as DriverConcept, Value as DriverValue};
use typedb_driver::given::{GivenRowEntry, GivenRows};
use typedb_driver::{
    Addresses, Credentials, DriverOptions, DriverTlsConfig, Error as DriverError, QueryOptions,
    Transaction, TransactionOptions, TransactionType, TypeDBDriver,
};

use crate::{
    Answer, Backend, BackendTransaction, Concept, Query, Row, TransactionKind, TypeqlConfig,
    TypeqlError, TypeqlResult, TypeqlTls,
};

/// One TypeDB database, reached through the official driver over gRPC.
///
/// Cheap to clone: every clone shares the one connection, which the driver multiplexes.
#[derive(Clone)]
pub struct DriverBackend {
    driver: Arc<TypeDBDriver>,
    database: String,
    options: TransactionOptions,
}

impl DriverBackend {
    /// Connects to the server `config` names. Whether its database exists is not asked here:
    /// [`ping`](Backend::ping) asks.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] when the credentials are missing or the address or the CA
    /// certificate cannot be read, and [`TypeqlError::Connection`] when the server does not
    /// answer or refuses the credentials.
    #[instrument(level = "debug", skip(config), fields(address = %config.address, database = %config.database, tls = config.is_tls_enabled()))]
    pub async fn connect(config: &TypeqlConfig) -> TypeqlResult<Self> {
        let (Some(username), Some(password)) = (&config.username, &config.password) else {
            return Err(TypeqlError::Config {
                reason: "a username and a password are required".to_owned(),
            });
        };
        let addresses = Addresses::try_from_address_str(&config.address).map_err(|error| {
            TypeqlError::Config {
                reason: format!("the address cannot be read: {error}"),
            }
        })?;
        let options =
            DriverOptions::new(tls_of(&config.tls)?).request_timeout(config.request_timeout);
        let credentials = Credentials::new(username.expose(), password.expose());
        let driver = TypeDBDriver::new(addresses, credentials, options)
            .await
            .map_err(classify)?;
        debug!("connected to TypeDB");

        let mut options = TransactionOptions::new();
        if let Some(timeout) = config.transaction_timeout {
            options = options.transaction_timeout(timeout);
        }
        if let Some(timeout) = config.schema_lock_timeout {
            options = options.schema_lock_acquire_timeout(timeout);
        }
        Ok(Self {
            driver: Arc::new(driver),
            database: config.database.clone(),
            options,
        })
    }

    /// The database this backend opens transactions on.
    #[must_use]
    pub fn database(&self) -> &str {
        &self.database
    }

    /// Creates the database `name` on the server.
    ///
    /// # Errors
    /// A [`TypeqlError`] when the server refuses, as it does a name already taken.
    #[instrument(level = "debug", skip(self), err(level = "debug", Debug))]
    pub async fn create_database(&self, name: &str) -> TypeqlResult<()> {
        self.driver.databases().create(name).await.map_err(classify)
    }

    /// Deletes the database `name` and everything in it.
    ///
    /// # Errors
    /// A [`TypeqlError`] when there is no such database, or the server refuses.
    #[instrument(level = "debug", skip(self), err(level = "debug", Debug))]
    pub async fn drop_database(&self, name: &str) -> TypeqlResult<()> {
        let database = self.driver.databases().get(name).await.map_err(classify)?;
        database.delete().await.map_err(classify)
    }

    /// The name of every database on the server.
    ///
    /// # Errors
    /// A [`TypeqlError`] when the server cannot be asked.
    #[instrument(level = "debug", skip(self), err(level = "debug", Debug))]
    pub async fn database_names(&self) -> TypeqlResult<Vec<String>> {
        let databases = self.driver.databases().all().await.map_err(classify)?;
        Ok(databases
            .iter()
            .map(|database| database.name().to_owned())
            .collect())
    }
}

impl std::fmt::Debug for DriverBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DriverBackend")
            .field("database", &self.database)
            .field("open", &self.driver.is_open())
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl Backend for DriverBackend {
    async fn begin(&self, kind: TransactionKind) -> TypeqlResult<Box<dyn BackendTransaction>> {
        let kind = match kind {
            TransactionKind::Read => TransactionType::Read,
            TransactionKind::Write => TransactionType::Write,
            TransactionKind::Schema => TransactionType::Schema,
        };
        let transaction = self
            .driver
            .transaction_with_options(&self.database, kind, self.options)
            .await
            .map_err(classify)?;
        Ok(Box::new(DriverTransaction { transaction }))
    }

    async fn ping(&self) -> TypeqlResult<()> {
        let exists = self
            .driver
            .databases()
            .contains(self.database.as_str())
            .await
            .map_err(classify)?;
        if exists {
            Ok(())
        } else {
            Err(TypeqlError::Config {
                reason: format!("the database `{}` does not exist", self.database),
            })
        }
    }

    async fn schema(&self) -> TypeqlResult<String> {
        let database = self
            .driver
            .databases()
            .get(self.database.as_str())
            .await
            .map_err(classify)?;
        database.schema().await.map_err(classify)
    }

    async fn close(&self) {
        if let Err(error) = self.driver.force_close() {
            warn!(%error, database = %self.database, "closing the TypeDB connection failed");
        }
    }
}

/// One transaction of the driver.
struct DriverTransaction {
    transaction: Transaction,
}

#[async_trait]
impl BackendTransaction for DriverTransaction {
    async fn query(&mut self, query: &Query) -> TypeqlResult<Answer> {
        // The type of each instance, so an attribute says which attribute type it is of.
        let options = QueryOptions::new().include_instance_types(true);
        let answer = self
            .transaction
            .query_with_options_and_rows(query.to_typeql(), options, given_rows(query)?)
            .await
            .map_err(classify)?;
        match answer {
            QueryAnswer::Ok(_) => Ok(Answer::Done),
            QueryAnswer::ConceptRowStream(_, stream) => {
                let rows: Vec<ConceptRow> = stream.try_collect().await.map_err(classify)?;
                rows.iter()
                    .map(row_of)
                    .collect::<TypeqlResult<_>>()
                    .map(Answer::Rows)
            }
            QueryAnswer::ConceptDocumentStream(_, stream) => {
                let documents: Vec<ConceptDocument> =
                    stream.try_collect().await.map_err(classify)?;
                documents
                    .into_iter()
                    .map(document_of)
                    .collect::<TypeqlResult<_>>()
                    .map(Answer::Documents)
            }
        }
    }

    async fn commit(self: Box<Self>) -> TypeqlResult<()> {
        self.transaction.commit().await.map_err(classify)
    }

    async fn rollback(self: Box<Self>) -> TypeqlResult<()> {
        if !self.transaction.is_open() {
            // A failed write already closed it, and the server discarded what it wrote.
            debug!("the transaction was already closed; nothing to roll back");
            return Ok(());
        }
        self.transaction.rollback().await.map_err(classify)?;
        self.transaction.close().await.map_err(classify)
    }
}

/// The driver's TLS settings for `tls`.
fn tls_of(tls: &TypeqlTls) -> TypeqlResult<DriverTlsConfig> {
    match tls {
        TypeqlTls::Disabled => Ok(DriverTlsConfig::disabled()),
        TypeqlTls::RootCa(path) => {
            DriverTlsConfig::enabled_with_root_ca(path).map_err(|error| TypeqlError::Config {
                reason: format!("the CA certificate cannot be read: {error}"),
            })
        }
        // `SystemRoots`, and any posture added later: verified against the system's roots.
        _ => Ok(DriverTlsConfig::enabled_with_native_root_ca()),
    }
}

/// The one `given` row carrying `query`'s bound values, or `None` when it binds nothing.
fn given_rows(query: &Query) -> TypeqlResult<Option<GivenRows>> {
    let bindings = query.bindings();
    if bindings.is_empty() {
        return Ok(None);
    }
    let names = bindings.iter().map(|(name, _)| name.clone()).collect();
    let row = bindings
        .iter()
        .map(|(_, value)| driver_value(value).map(GivenRowEntry::Value))
        .collect::<TypeqlResult<Vec<_>>>()?;
    let mut rows = GivenRows::new(names, 1);
    rows.push_row(row).map_err(classify)?;
    Ok(Some(rows))
}

/// `value` as the driver sends it.
fn driver_value(value: &Value) -> TypeqlResult<DriverValue> {
    Ok(match value {
        Value::Boolean(flag) => DriverValue::Boolean(*flag),
        Value::Integer(number) => DriverValue::Integer(*number),
        Value::Double(number) => DriverValue::Double(*number),
        Value::String(text) => DriverValue::String(text.clone()),
        Value::Date(date) => DriverValue::Date(*date),
        Value::Datetime(moment) => DriverValue::Datetime(*moment),
        Value::DatetimeTz(moment) => {
            DriverValue::DatetimeTZ(moment.with_timezone(&TimeZone::Fixed(*moment.offset())))
        }
        other => {
            return Err(TypeqlError::UnsupportedValue {
                value_type: other.value_type().to_string(),
            });
        }
    })
}

/// A value the driver read, as the neutral one.
fn value_of(value: &DriverValue) -> TypeqlResult<Value> {
    Ok(match value {
        DriverValue::Boolean(flag) => Value::Boolean(*flag),
        DriverValue::Integer(number) => Value::Integer(*number),
        DriverValue::Double(number) => Value::Double(*number),
        DriverValue::String(text) => Value::String(text.clone()),
        DriverValue::Date(date) => Value::Date(*date),
        DriverValue::Datetime(moment) => Value::Datetime(*moment),
        DriverValue::DatetimeTZ(moment) => Value::DatetimeTz(moment.fixed_offset()),
        DriverValue::Decimal(_) | DriverValue::Duration(_) | DriverValue::Struct(..) => {
            return Err(TypeqlError::UnsupportedValue {
                value_type: value.get_type_name().to_owned(),
            });
        }
    })
}

/// A concept the driver read, as the neutral one.
fn concept_of(concept: &DriverConcept) -> TypeqlResult<Concept> {
    let label = concept.get_label().to_owned();
    Ok(match concept {
        DriverConcept::Entity(entity) => Concept::Entity {
            label,
            instance: entity.iid.to_string(),
        },
        DriverConcept::Relation(relation) => Concept::Relation {
            label,
            instance: relation.iid.to_string(),
        },
        DriverConcept::Attribute(attribute) => Concept::Attribute {
            label,
            value: value_of(&attribute.value)?,
        },
        DriverConcept::Value(value) => Concept::Value(value_of(value)?),
        DriverConcept::EntityType(_)
        | DriverConcept::RelationType(_)
        | DriverConcept::RoleType(_)
        | DriverConcept::AttributeType(_) => Concept::Type { label },
    })
}

/// A row the driver read, as the neutral one.
fn row_of(row: &ConceptRow) -> TypeqlResult<Row> {
    row.get_column_names()
        .iter()
        .zip(&row.row)
        .map(|(name, concept)| {
            let concept = concept.as_ref().map_or(Ok(Concept::None), concept_of)?;
            Ok((name.clone(), concept))
        })
        .collect::<TypeqlResult<_>>()
        .map(Row::new)
}

/// A `fetch` document the driver read, as JSON.
fn document_of(document: ConceptDocument) -> TypeqlResult<serde_json::Value> {
    serde_json::to_value(document.into_json()).map_err(|error| TypeqlError::Server {
        code: String::new(),
        detail: format!("a fetched document is not JSON: {error}"),
    })
}

/// The error a driver error stands for.
///
/// The driver exposes a server error's outermost code through [`DriverError::code`] and the
/// codes of its causes only inside the text it formats, one bracketed code per cause. Both are
/// read here, as codes, and the message is never matched.
fn classify(error: DriverError) -> TypeqlError {
    let detail = error.to_string();
    let outermost = error.code();
    let codes: Vec<String> = std::iter::once(outermost.trim_matches(['[', ']']))
        .filter(|code| !code.is_empty())
        .chain(bracketed_codes(&detail))
        .map(str::to_owned)
        .collect();
    let classified = TypeqlError::from_server_codes(codes.iter().map(String::as_str), detail);
    match (classified, &error) {
        // No server code this crate knows, from the connection: the connection is the news.
        (TypeqlError::Server { detail, .. }, DriverError::Connection(_)) => {
            TypeqlError::Connection { detail }
        }
        (classified, _) => classified,
    }
}

/// Every `[ABC12]` in `text`, without its brackets: the shape of a TypeDB error code.
fn bracketed_codes(text: &str) -> impl Iterator<Item = &str> {
    text.split('[')
        .skip(1)
        .filter_map(|rest| rest.split_once(']').map(|(inside, _)| inside))
        .filter(|inside| is_error_code(inside))
}

/// Whether `candidate` is upper-case ASCII letters followed by digits.
fn is_error_code(candidate: &str) -> bool {
    let letters = candidate.bytes().take_while(u8::is_ascii_uppercase).count();
    let digits = &candidate[letters..];
    (2..=4).contains(&letters) && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, NaiveDate, TimeZone as _};
    use typedb_driver::error::ConnectionError;

    use super::*;

    #[test]
    fn every_bracketed_code_is_found_in_order() {
        let text = "\n[TSV9] Query failed.\nCaused: [QEX8] Write failed [not a code].\n\
                    Caused: [CNT9] Key taken for [person].";
        let codes: Vec<&str> = bracketed_codes(text).collect();
        assert_eq!(codes, ["TSV9", "QEX8", "CNT9"]);
    }

    #[test]
    fn brackets_around_anything_else_are_no_code() {
        for text in [
            "[person]", "[]", "[A1]", "[ABCDE1]", "[CNT]", "[cnt9]", "[CNT9", "CNT9]",
        ] {
            assert_eq!(bracketed_codes(text).count(), 0, "{text}");
        }
    }

    #[test]
    fn a_closed_transaction_is_a_connection_error() {
        let classified = classify(DriverError::Connection(
            ConnectionError::TransactionIsClosed,
        ));
        assert!(
            matches!(classified, TypeqlError::Connection { .. }),
            "{classified:?}"
        );
    }

    #[test]
    fn a_transaction_closed_by_a_conflict_is_the_conflict() {
        let closed = ConnectionError::TransactionIsClosedWithErrors {
            errors: "[STC2] Isolation conflict.".to_owned(),
        };
        let classified = classify(DriverError::Connection(closed));
        assert!(classified.is_conflict(), "{classified:?}");
    }

    #[test]
    fn an_error_with_no_code_is_kept_with_its_text() {
        let classified = classify(DriverError::Other("something else".to_owned()));
        assert!(
            matches!(&classified, TypeqlError::Server { code, detail } if code.is_empty() && detail == "something else"),
            "{classified:?}"
        );
    }

    #[test]
    fn every_neutral_value_goes_to_the_driver_and_comes_back() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 25).expect("a day");
        let moment = day.and_hms_nano_opt(13, 4, 5, 6).expect("a moment");
        let zoned = FixedOffset::east_opt(3600)
            .expect("an hour east")
            .from_local_datetime(&moment)
            .single()
            .expect("a zoned moment");
        for value in [
            Value::Boolean(true),
            Value::Integer(-3),
            Value::Double(0.5),
            Value::String("Ada".to_owned()),
            Value::Date(day),
            Value::Datetime(moment),
            Value::DatetimeTz(zoned),
        ] {
            let sent = driver_value(&value).expect("sendable");
            assert_eq!(value_of(&sent).expect("readable"), value);
        }
    }

    #[test]
    fn a_zoned_moment_keeps_its_offset() {
        let zoned = FixedOffset::west_opt(5 * 3600)
            .expect("five hours west")
            .with_ymd_and_hms(2026, 1, 2, 3, 4, 5)
            .single()
            .expect("a zoned moment");
        let sent = driver_value(&Value::DatetimeTz(zoned)).expect("sendable");
        let Value::DatetimeTz(read) = value_of(&sent).expect("readable") else {
            panic!("a zoned moment");
        };
        assert_eq!(read.offset(), zoned.offset());
        assert_eq!(read, zoned);
    }

    #[test]
    fn a_value_no_field_holds_is_refused_by_its_type_name() {
        let duration = DriverValue::Duration(typedb_driver::concept::value::Duration::new(1, 2, 3));
        let refused = value_of(&duration).expect_err("no field holds a duration");
        assert!(
            matches!(&refused, TypeqlError::UnsupportedValue { value_type } if value_type == "duration"),
            "{refused:?}"
        );
    }

    #[test]
    fn bound_values_travel_as_one_given_row() {
        let query = Query::new("match $p isa person, has person-name == $name;")
            .bind("name", Value::String("Ada".to_owned()))
            .bind("age", Value::Integer(36));
        let rows = given_rows(&query).expect("bindable").expect("a row");
        let (header, rows) = rows.into_parts();
        assert_eq!(header.width(), 2);
        assert_eq!(rows.len(), 1);
        assert!(
            given_rows(&Query::new("match $p isa person;"))
                .expect("bindable")
                .is_none()
        );
    }

    #[test]
    fn a_plain_or_a_verified_connection_is_built_from_the_posture() {
        assert!(!tls_of(&TypeqlTls::Disabled).expect("built").is_enabled());
        assert!(tls_of(&TypeqlTls::SystemRoots).expect("built").is_enabled());
    }
}
