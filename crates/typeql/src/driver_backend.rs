//! [`DriverBackend`]: the [`Backend`] over the official TypeDB driver.
//!
//! The only module of this crate that names `typedb_driver`.

use std::sync::Arc;
use std::time::Duration;

use arc_swap::ArcSwap;
use async_trait::async_trait;
use fundamental_core::model::typeql::Value;
use fundamental_core::secrets::SecretString;
use futures::TryStreamExt as _;
use tokio::time::{Instant, sleep};
use tracing::{debug, info, instrument, warn};
use typedb_driver::answer::{ConceptDocument, ConceptRow, QueryAnswer};
use typedb_driver::concept::value::TimeZone;
use typedb_driver::concept::{Concept as DriverConcept, Value as DriverValue};
use typedb_driver::given::{GivenRowEntry, GivenRows};
use typedb_driver::{
    Addresses, Credentials, DriverOptions, DriverTlsConfig, Error as DriverError, QueryOptions,
    Transaction, TransactionOptions, TransactionType, TypeDBDriver,
};

use crate::{
    Answer, Backend, BackendTransaction, BeginOptions, Concept, Query, Row, TransactionKind,
    TypeqlConfig, TypeqlError, TypeqlResult, TypeqlTls, install_tls_provider,
};

/// How long a rotation waits for the work still running on the replaced connection.
const DRAIN_BUDGET: Duration = Duration::from_secs(30);

/// How often the drain looks again.
const DRAIN_POLL: Duration = Duration::from_millis(100);

/// One TypeDB database, reached through the official driver over gRPC.
///
/// Cheap to clone: every clone shares the one connection, which the driver multiplexes. The
/// connection is replaceable under every clone: [`rotate_credentials`](Self::rotate_credentials)
/// reconnects as another user, and the transactions open at that moment finish on the
/// connection they began on.
#[derive(Clone)]
pub struct DriverBackend {
    /// Swapped whole on a rotation: the driver signs in again with the credentials it was
    /// built with, so a new credential needs a new driver.
    driver: Arc<ArcSwap<TypeDBDriver>>,
    database: String,
    options: TransactionOptions,
    /// Where a rotation reconnects to.
    address: String,
    tls: TypeqlTls,
    request_timeout: Duration,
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
        let endpoint = (config.address.as_str(), &config.tls, config.request_timeout);
        let driver = open(endpoint, username, password).await?;
        debug!("connected to TypeDB");

        let mut options = TransactionOptions::new();
        if let Some(timeout) = config.transaction_timeout {
            options = options.transaction_timeout(timeout);
        }
        if let Some(timeout) = config.schema_lock_timeout {
            options = options.schema_lock_acquire_timeout(timeout);
        }
        Ok(Self {
            driver: Arc::new(ArcSwap::from_pointee(driver)),
            database: config.database.clone(),
            options,
            address: config.address.clone(),
            tls: config.tls.clone(),
            request_timeout: config.request_timeout,
        })
    }

    /// Whether `config` could open a connection, as far as that is known without a server:
    /// its credentials are there, its address reads and its CA certificate can be read.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] saying which of those is refused.
    pub(crate) fn check(config: &TypeqlConfig) -> TypeqlResult<()> {
        if !config.has_credentials() {
            return Err(TypeqlError::Config {
                reason: "a username and a password are required".to_owned(),
            });
        }
        Addresses::try_from_address_str(config.address.as_str()).map_err(|error| {
            TypeqlError::Config {
                reason: format!("the address cannot be read: {error}"),
            }
        })?;
        tls_of(&config.tls).map(drop)
    }

    /// Reconnects as `username`, and moves every clone of this backend onto the new
    /// connection.
    ///
    /// The new connection is opened and asked for the database first; only one that answers
    /// replaces the old. A transaction open on the old connection finishes there: the
    /// rotation waits for those, up to thirty seconds, then closes the old connection, so the
    /// credential it replaced can be revoked once this returns.
    ///
    /// # Errors
    /// [`TypeqlError::Connection`] when the server does not answer or refuses the new
    /// credentials, [`TypeqlError::Config`] when they cannot see the database. Either way the
    /// old connection stays in use.
    #[instrument(level = "debug", skip_all, fields(op = "rotate", database = %self.database), err(level = "trace", Debug))]
    pub async fn rotate_credentials(
        &self,
        username: &SecretString,
        password: &SecretString,
    ) -> TypeqlResult<()> {
        let endpoint = (self.address.as_str(), &self.tls, self.request_timeout);
        let fresh = open(endpoint, username, password).await?;
        database_exists(&fresh, &self.database).await?;
        let replaced = self.driver.swap(Arc::new(fresh));
        info!(
            database = %self.database,
            "TypeDB connection reconnected and swapped after credential rotation"
        );
        drain(replaced, &self.database).await;
        Ok(())
    }

    /// Creates the user `username` on the server. Only an administrator may.
    ///
    /// # Errors
    /// A [`TypeqlError`] when the server refuses, as it does a name already taken.
    #[instrument(level = "debug", skip_all, err(level = "trace", Debug))]
    pub async fn create_user(&self, username: &str, password: &SecretString) -> TypeqlResult<()> {
        let driver = self.driver.load_full();
        driver
            .users()
            .create(username, password.expose().as_str())
            .await
            .map_err(classify)
    }

    /// Deletes the user `username`. Only an administrator may.
    ///
    /// # Errors
    /// [`TypeqlError::Config`] when there is no such user, or a [`TypeqlError`] when the
    /// server refuses.
    #[instrument(level = "debug", skip_all, err(level = "trace", Debug))]
    pub async fn delete_user(&self, username: &str) -> TypeqlResult<()> {
        let driver = self.driver.load_full();
        let user = driver.users().get(username).await.map_err(classify)?;
        match user {
            Some(user) => user.delete().await.map_err(classify),
            None => Err(TypeqlError::Config {
                reason: "no such user to delete".to_owned(),
            }),
        }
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
    #[instrument(level = "debug", skip(self), err(level = "trace", Debug))]
    pub async fn create_database(&self, name: &str) -> TypeqlResult<()> {
        let driver = self.driver.load_full();
        driver.databases().create(name).await.map_err(classify)
    }

    /// Deletes the database `name` and everything in it.
    ///
    /// # Errors
    /// A [`TypeqlError`] when there is no such database, or the server refuses.
    #[instrument(level = "debug", skip(self), err(level = "trace", Debug))]
    pub async fn drop_database(&self, name: &str) -> TypeqlResult<()> {
        let driver = self.driver.load_full();
        let database = driver.databases().get(name).await.map_err(classify)?;
        database.delete().await.map_err(classify)
    }

    /// The name of every database on the server.
    ///
    /// # Errors
    /// A [`TypeqlError`] when the server cannot be asked.
    #[instrument(level = "debug", skip(self), err(level = "trace", Debug))]
    pub async fn database_names(&self) -> TypeqlResult<Vec<String>> {
        let driver = self.driver.load_full();
        let databases = driver.databases().all().await.map_err(classify)?;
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
            .field("open", &self.driver.load().is_open())
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl Backend for DriverBackend {
    async fn begin(
        &self,
        kind: TransactionKind,
        options: &BeginOptions,
    ) -> TypeqlResult<Box<dyn BackendTransaction>> {
        let kind = match kind {
            TransactionKind::Read => TransactionType::Read,
            TransactionKind::Write => TransactionType::Write,
            TransactionKind::Schema => TransactionType::Schema,
        };
        let mut limits = self.options;
        if let Some(timeout) = options.timeout {
            limits = limits.transaction_timeout(timeout);
        }
        if let Some(timeout) = options.schema_lock_timeout {
            limits = limits.schema_lock_acquire_timeout(timeout);
        }
        let driver = self.driver.load_full();
        let transaction = driver
            .transaction_with_options(&self.database, kind, limits)
            .await
            .map_err(classify)?;
        Ok(Box::new(DriverTransaction {
            transaction,
            _driver: driver,
        }))
    }

    async fn ping(&self) -> TypeqlResult<()> {
        database_exists(&self.driver.load_full(), &self.database).await
    }

    async fn schema(&self) -> TypeqlResult<String> {
        let database = self
            .driver
            .load_full()
            .databases()
            .get(self.database.as_str())
            .await
            .map_err(classify)?;
        database.schema().await.map_err(classify)
    }

    async fn close(&self) {
        if let Err(error) = self.driver.load().force_close() {
            warn!(%error, database = %self.database, "closing the TypeDB connection failed");
        }
    }
}

/// One transaction of the driver.
struct DriverTransaction {
    transaction: Transaction,
    /// The connection the transaction began on, kept open until it ends: a rotation swaps
    /// the backend's connection, and dropping a driver closes what runs on it. Declared
    /// after the transaction, so it is dropped after it.
    _driver: Arc<TypeDBDriver>,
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

    async fn close(self: Box<Self>) -> TypeqlResult<()> {
        if !self.transaction.is_open() {
            debug!("the transaction was already closed; nothing to close");
            return Ok(());
        }
        self.transaction.close().await.map_err(classify)
    }
}

/// A connection to the server at `endpoint` (its address, its TLS posture and the time a
/// request may take), signed in as `username`.
async fn open(
    endpoint: (&str, &TypeqlTls, Duration),
    username: &SecretString,
    password: &SecretString,
) -> TypeqlResult<TypeDBDriver> {
    let (address, tls, request_timeout) = endpoint;
    // The driver's gRPC stack builds its TLS configuration without naming a provider, and a
    // build with TypeDB has two compiled in: rustls panics there unless one is installed.
    // Whatever the posture, since whatever speaks TLS after this needs it as well.
    install_tls_provider();
    let addresses =
        Addresses::try_from_address_str(address).map_err(|error| TypeqlError::Config {
            reason: format!("the address cannot be read: {error}"),
        })?;
    let options = DriverOptions::new(tls_of(tls)?).request_timeout(request_timeout);
    let credentials = Credentials::new(username.expose(), password.expose());
    TypeDBDriver::new(addresses, credentials, options)
        .await
        .map_err(classify)
}

/// Asks `driver` whether `database` exists: one authenticated round trip.
async fn database_exists(driver: &TypeDBDriver, database: &str) -> TypeqlResult<()> {
    let exists = driver
        .databases()
        .contains(database)
        .await
        .map_err(classify)?;
    if exists {
        Ok(())
    } else {
        Err(TypeqlError::Config {
            reason: format!("the database `{database}` does not exist"),
        })
    }
}

/// Waits for the work still running on `replaced`, then closes it.
///
/// Each transaction, and each request in flight, holds the connection it began on, so the
/// count of holders is the work left. Past [`DRAIN_BUDGET`] the connection is closed under
/// whatever is left: its credential is about to be revoked anyway.
async fn drain(replaced: Arc<TypeDBDriver>, database: &str) {
    let in_use = holders_after_budget(&replaced).await;
    if in_use > 0 {
        warn!(
            database = %database,
            budget_secs = DRAIN_BUDGET.as_secs(),
            in_use,
            "work on the replaced credential was still running when the drain ended; its \
             connection is closed under it"
        );
    }
    close_replaced(&replaced, database);
}

/// Closes a connection a rotation replaced. A failure is logged: nothing runs on it any more.
fn close_replaced(replaced: &TypeDBDriver, database: &str) {
    if let Err(error) = replaced.force_close() {
        warn!(%error, database = %database, "closing the replaced TypeDB connection failed");
    }
}

/// How many transactions and requests still hold `replaced` once none does or
/// [`DRAIN_BUDGET`] has passed, whichever comes first.
async fn holders_after_budget(replaced: &Arc<TypeDBDriver>) -> usize {
    let deadline = Instant::now() + DRAIN_BUDGET;
    loop {
        let holders = Arc::strong_count(replaced).saturating_sub(1);
        if holders == 0 || Instant::now() >= deadline {
            return holders;
        }
        sleep(DRAIN_POLL).await;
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
