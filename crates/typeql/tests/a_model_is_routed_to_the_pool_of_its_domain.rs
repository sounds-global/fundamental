//! A registry of named connections hands each model the pool of its domain: here over engines
//! written in this file, one per domain, each of which says which one was asked.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use fundamental_core::Error as _;
use fundamental_core::Model;
use fundamental_core::ReadinessProbe as _;
use fundamental_core::model::typeql::{
    AttributeType, DecodeRefusal, EntityType, OwnedValues, Value,
};
use fundamental_core::model::{
    BoundTo, Connection, Primary, TypeqlDb, TypeqlEntity, TypeqlRelation,
};
use fundamental_db::{HealthCheck, PoolProbe};
use fundamental_macros::{Entity, Relation};
use fundamental_typeql::{
    Backend, BackendTransaction, BeginOptions, TransactionKind, TypeqlConnections, TypeqlError,
    TypeqlMetrics, TypeqlPool, TypeqlResult,
};

/// An entity of the default domain.
#[derive(Entity, Debug, PartialEq)]
#[entity(plays(Friendship::friend))]
struct Person {
    #[entity(id)]
    id: String,
}

/// A relation of the default domain.
#[derive(Relation)]
struct Friendship {
    #[relation(role(Person))]
    friend: String,
    since: i64,
}

/// An entity of the `graph` domain, with `Person`'s shape. Written by hand, as a model with no
/// derive is.
struct Node(Person);

impl Model for Node {
    const TYPE_NAME: &'static str = "Node";
}

impl BoundTo<TypeqlDb> for Node {}

impl TypeqlEntity for Node {
    type Id = String;

    fn id(&self) -> &String {
        self.0.id()
    }

    const TYPE: EntityType = Person::TYPE;
    const ATTRIBUTES: &'static [AttributeType] = Person::ATTRIBUTES;

    fn each_owned(&self, visit: &mut dyn FnMut(&'static str, Value)) {
        self.0.each_owned(visit);
    }

    fn from_owned(owned: &mut OwnedValues) -> Result<Self, DecodeRefusal> {
        Person::from_owned(owned).map(Self)
    }

    const DOMAIN: &'static str = "graph";
}

/// The typed name of the `graph` connection.
struct Graph;

impl Connection for Graph {
    const NAME: &'static str = "graph";
}

/// An entity the derive routes to the `graph` domain by its name.
#[derive(Entity, Debug, PartialEq)]
#[entity(domain = "graph", plays(Edge::endpoint))]
struct Vertex {
    #[entity(id)]
    id: String,
}

/// A relation the derive routes to the `graph` domain by the connection's type.
#[derive(Relation)]
#[relation(connection = Graph)]
struct Edge {
    #[relation(role(Vertex))]
    endpoint: String,
}

/// Which engines were asked for a transaction, or told to close, in order.
type Asked = Arc<Mutex<Vec<&'static str>>>;

/// An engine that notes it was asked or closed, and opens nothing.
struct Engine {
    name: &'static str,
    asked: Asked,
    reachable: bool,
}

#[async_trait]
impl Backend for Engine {
    async fn begin(
        &self,
        _kind: TransactionKind,
        _options: &BeginOptions,
    ) -> TypeqlResult<Box<dyn BackendTransaction>> {
        self.asked.lock().expect("asked").push(self.name);
        Err(TypeqlError::UnexpectedAnswer {
            expected: "no transaction",
        })
    }

    async fn ping(&self) -> TypeqlResult<()> {
        if self.reachable {
            Ok(())
        } else {
            Err(TypeqlError::Connection {
                detail: "refused".to_owned(),
            })
        }
    }

    async fn schema(&self) -> TypeqlResult<String> {
        Ok(String::new())
    }

    async fn close(&self) {
        self.asked.lock().expect("asked").push(self.name);
    }
}

fn pool(name: &'static str, asked: &Asked, reachable: bool) -> TypeqlPool {
    TypeqlPool::from_backend(Engine {
        name,
        asked: Arc::clone(asked),
        reachable,
    })
    .with_database_name(name)
}

/// A registry with an unnamed pool and a `graph` one, and the note of which was asked.
fn registry() -> (TypeqlConnections, Asked) {
    let asked = Asked::default();
    let named = HashMap::from([("graph".to_owned(), pool("graph", &asked, true))]);
    let connections = TypeqlConnections::new(Some(pool("default", &asked, true)), named);
    (connections, asked)
}

fn asked(asked: &Asked) -> Vec<&'static str> {
    asked.lock().expect("asked").clone()
}

#[tokio::test]
async fn an_entity_is_stored_through_the_pool_of_its_domain() {
    let (connections, seen) = registry();

    let people = connections.repository::<Person>().expect("routed");
    let nodes = connections.repository::<Node>().expect("routed");
    let _ = people.find(&"ada".to_owned()).await;
    let _ = nodes.find(&"ada".to_owned()).await;

    assert_eq!(asked(&seen), ["default", "graph"]);
}

#[tokio::test]
async fn a_derived_model_is_stored_through_the_pool_of_the_domain_it_names() {
    let (connections, seen) = registry();
    assert_eq!(<Vertex as TypeqlEntity>::DOMAIN, "graph");
    assert_eq!(<Edge as TypeqlRelation>::DOMAIN, "graph");
    assert_eq!(<Person as TypeqlEntity>::DOMAIN, "default");
    assert_eq!(<Friendship as TypeqlRelation>::DOMAIN, "default");

    let vertices = connections.repository::<Vertex>().expect("routed");
    let edges = connections.relations::<Edge>().expect("routed");
    let _ = vertices.find(&"a".to_owned()).await;
    let _ = edges.count().await;
    let _ = connections
        .repository::<Person>()
        .expect("routed")
        .count()
        .await;

    assert_eq!(asked(&seen), ["graph", "graph", "default"]);
}

#[tokio::test]
async fn a_relation_is_stored_through_the_pool_of_its_domain() {
    let (connections, seen) = registry();

    let friendships = connections.relations::<Friendship>().expect("routed");
    let _ = friendships.count().await;

    assert_eq!(asked(&seen), ["default"]);
    assert_eq!(
        connections
            .pool_for_relation::<Friendship>()
            .expect("routed")
            .database_name(),
        "default"
    );
}

#[test]
fn a_pool_is_found_by_its_model_its_marker_or_its_name() {
    let (connections, _) = registry();

    let by_model = connections.pool_for::<Node>().expect("routed");
    let by_marker = connections.pool_of::<Graph>().expect("routed");
    let by_name = connections.pool_for_domain("graph").expect("routed");
    let unnamed = connections.pool_of::<Primary>().expect("routed");

    assert_eq!(by_model.database_name(), "graph");
    assert_eq!(by_marker.database_name(), "graph");
    assert_eq!(by_name.database_name(), "graph");
    assert_eq!(unnamed.database_name(), "default");
}

#[test]
fn a_domain_with_no_connection_is_refused_by_its_name() {
    let (connections, _) = registry();

    let refused = connections
        .pool_for_domain("reports")
        .expect_err("not configured");

    assert_eq!(refused.error_code(), "TYPEQL_015");
    assert_eq!(refused.http_status_code(), 500);
    let developer = refused.developer_message().unwrap_or_default();
    assert!(developer.contains("'reports'"), "{developer}");
}

#[test]
fn a_model_of_the_default_domain_is_refused_when_only_named_pools_exist() {
    let seen = Asked::default();
    let named = HashMap::from([("graph".to_owned(), pool("graph", &seen, true))]);
    let connections = TypeqlConnections::new(None, named);

    let Err(refused) = connections.repository::<Person>() else {
        panic!("the default domain has no pool");
    };

    let developer = refused.developer_message().unwrap_or_default();
    assert!(developer.contains("'default'"), "{developer}");
    assert!(connections.repository::<Node>().is_ok());
}

#[test]
fn a_provided_pool_is_registered_under_its_markers_name() {
    let seen = Asked::default();
    let connections = TypeqlConnections::new(None, HashMap::new())
        .provide::<Graph>(pool("graph", &seen, true))
        .provide::<Primary>(pool("primary", &seen, true));

    assert_eq!(
        connections
            .pool_for::<Node>()
            .expect("routed")
            .database_name(),
        "graph"
    );
    assert_eq!(
        connections
            .pool_for::<Person>()
            .expect("routed")
            .database_name(),
        "primary"
    );
    let domains: Vec<String> = connections
        .instances()
        .into_iter()
        .map(|(domain, _)| domain)
        .collect();
    assert_eq!(domains, ["default", "graph"]);
}

#[test]
fn every_pool_taken_out_records_through_the_registrys_collector() {
    let (connections, _) = registry();
    assert!(connections.metrics().is_none());
    assert!(
        connections
            .pool_for::<Person>()
            .expect("routed")
            .metrics()
            .is_none()
    );

    let connections = connections.with_metrics(Arc::new(TypeqlMetrics::new()));

    assert!(connections.metrics().is_some());
    for (domain, pool) in connections.instances() {
        assert!(pool.metrics().is_some(), "{domain}");
    }
    let rendered = format!("{connections:?}");
    assert!(rendered.contains("has_metrics: true"), "{rendered}");
    assert!(rendered.contains("\"graph\""), "{rendered}");
}

#[tokio::test]
async fn health_is_reported_per_connection_and_fails_as_a_whole_when_one_is_down() {
    let (healthy, _) = registry();
    HealthCheck::health_check(&healthy)
        .await
        .expect("every database answers");

    let seen = Asked::default();
    let named = HashMap::from([("graph".to_owned(), pool("graph", &seen, false))]);
    let degraded = TypeqlConnections::new(Some(pool("default", &seen, true)), named);

    let report = degraded.health().await;
    let outcomes: Vec<(&str, bool)> = report
        .iter()
        .map(|(domain, answer)| (domain.as_str(), answer.is_ok()))
        .collect();
    assert_eq!(outcomes, [("default", true), ("graph", false)]);

    let refused = HealthCheck::health_check(&degraded)
        .await
        .expect_err("one database is down");
    assert_eq!(refused.error_code(), "TYPEQL_008");
    assert_eq!(refused.http_status_code(), 503);
}

#[tokio::test]
async fn each_connection_is_a_readiness_probe_under_a_name_of_its_own() {
    let seen = Asked::default();
    let named = HashMap::from([("graph".to_owned(), pool("graph", &seen, false))]);
    let connections = TypeqlConnections::new(Some(pool("default", &seen, true)), named);

    let up = PoolProbe::new(
        "typeql",
        connections.pool_for_domain("default").expect("routed"),
    );
    let down = PoolProbe::new(
        "typeql.graph",
        connections.pool_for_domain("graph").expect("routed"),
    );
    let whole = PoolProbe::new("typeql.all", connections);

    assert_eq!(down.name(), "typeql.graph");
    up.check().await.expect("the default database answers");
    down.check().await.expect_err("the graph database is down");
    whole.check().await.expect_err("one database is down");
}

#[tokio::test]
async fn closing_the_registry_closes_the_pool_of_every_domain() {
    let (connections, seen) = registry();

    connections.close().await;

    assert_eq!(asked(&seen), ["default", "graph"]);
}
