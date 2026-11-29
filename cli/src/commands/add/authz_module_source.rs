//! [`authz_module_source`]: the `src/authz.rs` that `fun add authz` writes into an app.

/// The app's `src/authz.rs`: the schema assembled from `namespaces`, each a namespace of one of
/// the app's domains by its path (`domain_acme::authz::Document`), the engine that checks it,
/// and the state that hands the engine to a route. It declares no namespace of its own.
///
/// The namespaces are listed in one `assemble_schema! { … }` line, which
/// `fun generate namespace --app` adds to; an empty list assembles an empty schema, so the
/// module builds before the first namespace exists.
pub(super) fn authz_module_source(namespaces: &[String]) -> String {
    let list = if namespaces.is_empty() {
        "{}".to_owned()
    } else {
        format!("{{ {} }}", namespaces.join(", "))
    };
    format!("{HEAD}    assemble_schema! {list}\n{TAIL}")
}

/// Everything before the list of namespaces.
const HEAD: &str = r#"//! Authorization for this app: the schema assembled from its domains' namespaces, and the
//! engine that checks it.

use std::sync::Arc;

use fundamental::authz::AuthzError;
use fundamental::authz::authorizer::{DynAuthorizer, HasAuthorizer, NativeEngine};
use fundamental::authz::schema::SchemaIr;
use fundamental::authz::tuple::TupleStore;

/// Assembles a schema from the namespace types it lists; an empty list is an empty schema.
macro_rules! assemble_schema {
    ($($namespace:ty),* $(,)?) => {
        SchemaIr::builder()$(.namespace::<$namespace>())*.build()
    };
}

/// The namespaces the app checks permissions on, each declared in a domain's `authz` module.
fn assembled() -> Result<SchemaIr, AuthzError> {
    // List each `<domain>::authz::<Namespace>` the app checks; `fun generate namespace --app`
    // adds to it.
"#;

/// Everything after the list of namespaces.
const TAIL: &str = r#"}

/// The compiled schema; build it once and share it.
///
/// # Panics
/// If a namespace's `#[relation(...)]` names a namespace or a relation the schema lacks.
#[must_use]
pub fn schema() -> Arc<SchemaIr> {
    Arc::new(assembled().expect("the authorization schema compiles"))
}

/// Builds the authorizer over `store`.
pub fn authorizer<S: TupleStore + 'static>(store: S) -> Arc<dyn DynAuthorizer> {
    Arc::new(NativeEngine::new(store, schema()))
}

/// Your application state; `authorize(...)` reaches the authorizer through it.
#[derive(Clone)]
pub struct AppState {
    authz: Arc<dyn DynAuthorizer>,
}

impl AppState {
    /// Builds the state over an authorizer.
    #[must_use]
    pub fn new(authz: Arc<dyn DynAuthorizer>) -> Self {
        Self { authz }
    }
}

impl HasAuthorizer for AppState {
    fn authorizer(&self) -> &dyn DynAuthorizer {
        self.authz.as_ref()
    }
}

// Ask and manage permissions with `AuthorizerExt`, naming the namespaces of the domains:
//
//     use fundamental::authz::authorizer::AuthorizerExt;
//     use fundamental::authz::schema::{NamespaceExt, RelationExt};
//
//     authz.grant(User::subject("alice"), Document::Owner, "readme").await?;
//     if authz.can(User::subject("alice"), Document::Viewer, "readme").await? { /* … */ }
//     let docs = authz.list(&principal, Document::Viewer).await?;
//
//     // A route guard, checked against the schema at compile time (`authz-server`):
//     use fundamental::authz::middleware::authorize;
//
//     #[action(GET, "/documents/{id}", auth, authorize(Document::Viewer))]
//     async fn read_document(ctx: HttpContext<AppState>, _: ()) -> Result<Document, AnyError> {
//     }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn the_schema_lists_each_namespace_on_one_line() {
        let src = authz_module_source(&paths(&["d::authz::Document", "d::authz::User"]));
        assert!(
            src.contains("\n    assemble_schema! { d::authz::Document, d::authz::User }\n}\n"),
            "{src}"
        );
    }

    #[test]
    fn no_namespace_is_an_empty_list() {
        let src = authz_module_source(&[]);
        assert!(src.contains("\n    assemble_schema! {}\n}\n"), "{src}");
    }

    #[test]
    fn the_module_declares_no_namespace() {
        let src = authz_module_source(&paths(&["d::authz::Document"]));
        assert!(!src.contains("derive(Namespace)"), "{src}");
        assert!(!src.contains("enum "), "{src}");
    }

    #[test]
    fn the_generated_source_parses() {
        syn::parse_file(&authz_module_source(&paths(&["d::authz::Document"])))
            .expect("the authz module parses");
        syn::parse_file(&authz_module_source(&[])).expect("the empty authz module parses");
    }
}
