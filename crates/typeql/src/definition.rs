//! [`TypeqlDefinition`]: several models defined together, in an order TypeDB accepts.

use std::collections::BTreeMap;

use fundamental_core::Error as _;
use fundamental_core::model::typeql::{AttributeType, Plays, check_label};
use fundamental_core::model::{TypeqlEntity, TypeqlRelation};
use tracing::{debug, instrument, warn};

use crate::migration::SchemaModel;
use crate::role_stubs::role_stubs;
use crate::{Query, TransactionKind, TypeqlError, TypeqlFunction, TypeqlPool, TypeqlResult};

/// The types of several models, declared by one `define` in one schema transaction.
///
/// An entity's `plays` names a relation's role, so the relation must exist before the entity
/// is defined. The models are listed in any order; the `define` declares every attribute type
/// once, then the relation types, then the entity types. A role played in a relation that is
/// not among the models is declared with it, as `relation <label>, relates <role>;`: enough
/// for the player to be defined, and what the relation's own definition later completes.
///
/// ```no_run
/// # use fundamental_macros::{Entity, Relation};
/// # use fundamental_typeql::{TypeqlError, TypeqlPool};
/// #[derive(Entity)]
/// #[entity(plays(Employment::employee))]
/// struct Person {
///     #[entity(id)]
///     id: String,
/// }
///
/// #[derive(Entity)]
/// #[entity(plays(Employment::employer))]
/// struct Company {
///     #[entity(id)]
///     id: String,
/// }
///
/// #[derive(Relation)]
/// struct Employment {
///     #[relation(role(Person))]
///     employee: String,
///     #[relation(role(Company))]
///     employer: String,
/// }
///
/// # async fn example(pool: &TypeqlPool) -> Result<(), TypeqlError> {
/// pool.definition()
///     .entity::<Person>()
///     .entity::<Company>()
///     .relation::<Employment>()
///     .define()
///     .await?;
/// # Ok(())
/// # }
/// ```
///
/// Like [`TypeqlPool::define`], it is enough to give a test or a first run its schema and
/// safe to repeat, and it is not a migration: it never removes or changes a type.
#[must_use = "a schema declares nothing until `define` runs it"]
#[derive(Debug, Clone)]
pub struct TypeqlDefinition {
    pool: TypeqlPool,
    attributes: Vec<String>,
    relations: Vec<String>,
    entities: Vec<String>,
    /// The functions, each by its name and as its `fun` text.
    functions: Vec<(&'static str, String)>,
    /// Every role a model added plays.
    plays: Vec<Plays>,
    /// The labels of the relations added: those need no stub.
    declared: Vec<&'static str>,
    /// The first model that cannot be declared, and why.
    refused: Option<(&'static str, String)>,
}

impl TypeqlDefinition {
    /// A schema of no model yet, to be defined on `pool`.
    pub(crate) const fn on(pool: TypeqlPool) -> Self {
        Self {
            pool,
            attributes: Vec::new(),
            relations: Vec::new(),
            entities: Vec::new(),
            functions: Vec::new(),
            plays: Vec::new(),
            declared: Vec::new(),
            refused: None,
        }
    }

    /// Adds the entity `E`: its attribute types, their supertypes and its entity type.
    pub fn entity<E: TypeqlEntity>(mut self) -> Self {
        self.attributes(E::TYPE.label, E::ATTRIBUTES);
        for ancestors in E::ATTRIBUTE_ANCESTORS {
            self.attributes(E::TYPE.label, ancestors);
        }
        self.plays(E::TYPE.label, E::TYPE.plays);
        self.entities.push(E::TYPE.to_string());
        self
    }

    /// Adds the relation `R`: its attribute types, their supertypes and its relation type.
    pub fn relation<R: TypeqlRelation>(mut self) -> Self {
        self.attributes(R::TYPE.label, R::ATTRIBUTES);
        for ancestors in R::ATTRIBUTE_ANCESTORS {
            self.attributes(R::TYPE.label, ancestors);
        }
        self.plays(R::TYPE.label, R::TYPE.plays);
        self.declared.push(R::TYPE.label);
        self.relations.push(R::TYPE.to_string());
        self
    }

    /// Adds the function `F`, a `#[typeql::function]`: it is declared after every type, and
    /// with the other functions added, so they may call each other.
    ///
    /// TypeDB refuses to define a function that exists (`FUN5`), even unchanged, so
    /// [`define`](Self::define) reads the database's functions first: a function it does not
    /// have is defined, one whose text differs is redefined, and one that is the same is
    /// left alone. A function is never removed here: a schema that lives longer than a test
    /// retires its functions through [migrations](crate::migration).
    pub fn function<F: TypeqlFunction>(mut self) -> Self {
        let definition = F::definition();
        if !self.functions.iter().any(|(_, known)| *known == definition) {
            self.functions.push((F::NAME, definition));
        }
        self
    }

    /// Records the roles `model` plays, refusing a relation or role TypeQL cannot name.
    fn plays(&mut self, model: &'static str, plays: &[Plays]) {
        let labels = plays
            .iter()
            .flat_map(|played| [played.relation, played.role]);
        for label in labels {
            if let Err(refusal) = check_label(label) {
                self.refused
                    .get_or_insert((model, format!("`{label}` cannot be a label: {refusal}")));
            }
        }
        self.plays.extend_from_slice(plays);
    }

    /// Adds the model labelled `model` and its `attributes`, each attribute type once.
    fn attributes(&mut self, model: &'static str, attributes: &[AttributeType]) {
        let labels =
            std::iter::once(model).chain(attributes.iter().map(|attribute| attribute.label));
        for label in labels {
            if let Err(refusal) = check_label(label) {
                self.refused
                    .get_or_insert((model, format!("`{label}` cannot be a label: {refusal}")));
            }
        }
        for attribute in attributes {
            let statement = attribute.to_string();
            if !self.attributes.contains(&statement) {
                self.attributes.push(statement);
            }
        }
    }

    /// The one `define` that declares every model added to an empty database: the attribute
    /// types, then the relation types, then the entity types, then the functions. `None`
    /// when no model was added.
    ///
    /// [`define`](Self::define) runs this query when the database has none of the functions
    /// added; otherwise it leaves out those the database has, and redefines the ones that
    /// changed.
    ///
    /// # Errors
    /// [`TypeqlError::InvalidModel`] when a model's label is one TypeQL cannot name.
    pub fn query(&self) -> TypeqlResult<Option<Query>> {
        let mut statements = self.types()?;
        statements.extend(self.functions.iter().map(|(_, written)| written.clone()));
        Ok(define_of(&statements))
    }

    /// The statement of every type added: the attribute types, the roles played in relations
    /// that were not added, the relation types, then the entity types.
    fn types(&self) -> TypeqlResult<Vec<String>> {
        if let Some((entity, reason)) = &self.refused {
            return Err(TypeqlError::InvalidModel {
                entity,
                reason: reason.clone(),
            });
        }
        let stubs = role_stubs(&self.plays, &self.declared);
        Ok(self
            .attributes
            .iter()
            .chain(&stubs)
            .chain(&self.relations)
            .chain(&self.entities)
            .cloned()
            .collect())
    }

    /// The schema queries that bring the database to what was added, in the order they run:
    /// one `define` of the types and of the functions the database does not have, then a
    /// `redefine` for each function whose text differs from the database's.
    async fn steps(&self) -> TypeqlResult<Vec<Query>> {
        let mut statements = self.types()?;
        let mut redefined = Vec::new();
        let live = if self.functions.is_empty() {
            BTreeMap::new()
        } else {
            self.live_functions().await?
        };
        for (name, definition) in &self.functions {
            // A function the database has as written is left alone.
            match live.get(*name) {
                None => statements.push(definition.clone()),
                Some(have) if *have == written(definition) => {}
                Some(_) => redefined.push(Query::new(format!("redefine {definition}"))),
            }
        }
        debug!(
            functions = self.functions.len(),
            redefined = redefined.len(),
            "the functions added were compared with the database's"
        );
        let mut steps: Vec<Query> = define_of(&statements).into_iter().collect();
        steps.extend(redefined);
        Ok(steps)
    }

    /// The functions the database defines, each by its name and as TypeDB's grammar writes it.
    ///
    /// A schema that cannot be read is logged and taken to hold none, so every function is
    /// defined as new and the server refuses the ones it has.
    async fn live_functions(&self) -> TypeqlResult<BTreeMap<String, String>> {
        let text = self.pool.schema().await?;
        match SchemaModel::parse_live(&text) {
            Ok(model) => Ok(model.functions),
            Err(unread) => {
                // By its code: the refusal quotes schema text.
                warn!(
                    code = unread.error_code(),
                    "the live schema could not be read for its functions; each is defined as new"
                );
                Ok(BTreeMap::new())
            }
        }
    }

    /// Declares every model added, in a schema transaction of its own: all of them or none.
    ///
    /// Safe to repeat, functions included: see [`function`](Self::function). The database's
    /// functions are read before the transaction opens, so a function another process
    /// defines in between is refused by the server (`FUN5`) and nothing is changed.
    ///
    /// # Errors
    /// [`TypeqlError::InvalidModel`] when a model's label is one TypeQL cannot name,
    /// [`TypeqlError::SchemaLocked`] while another schema transaction is open, or a
    /// [`TypeqlError`] when the server refuses the definition.
    #[instrument(
        level = "debug",
        skip(self),
        fields(op = "define_schema", relations = self.relations.len(), entities = self.entities.len()),
        err(level = "trace", Debug)
    )]
    pub async fn define(self) -> TypeqlResult<()> {
        let steps = self.steps().await?;
        if steps.is_empty() {
            debug!("nothing was added that the database does not have; nothing to define");
            return Ok(());
        }
        let tx = self.pool.begin(TransactionKind::Schema).await?;
        for step in &steps {
            if let Err(error) = tx.query(step).await {
                if let Err(rollback) = tx.rollback().await {
                    // By its codes: the server's own account can quote a value.
                    warn!(
                        code = rollback.error_code(),
                        server_code = rollback.server_code(),
                        "rollback after a refused definition failed"
                    );
                }
                return Err(error);
            }
        }
        tx.commit().await
    }
}

/// `define` and every one of `statements`, or `None` when there is none.
fn define_of(statements: &[String]) -> Option<Query> {
    (!statements.is_empty()).then(|| Query::new(format!("define\n{}", statements.join("\n"))))
}

/// `definition` as TypeDB's grammar writes it back, which is how a schema read from the
/// database holds it; as it stands when it is not TypeQL, for the server to say so.
fn written(definition: &str) -> String {
    typeql::parse_definition_function(definition)
        .map_or_else(|_| definition.to_owned(), |parsed| parsed.to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use fundamental_macros::{Entity, Relation};

    use super::*;
    use crate::{Backend, BackendTransaction, BeginOptions};

    #[derive(Entity)]
    #[entity(plays(Employment::employee, Employment::witnesses))]
    struct Person {
        #[entity(id)]
        id: String,
        name: String,
    }

    #[derive(Entity)]
    #[entity(plays(Employment::employer))]
    struct Company {
        #[entity(id)]
        id: String,
    }

    #[derive(Relation)]
    struct Employment {
        #[relation(role(Person))]
        employee: String,
        #[relation(role(Company))]
        employer: String,
        #[relation(role(Person))]
        witnesses: BTreeSet<String>,
        since: i64,
    }

    /// A backend nothing is ever sent to.
    struct Unreached;

    #[async_trait::async_trait]
    impl Backend for Unreached {
        async fn begin(
            &self,
            _kind: TransactionKind,
            _options: &BeginOptions,
        ) -> TypeqlResult<Box<dyn BackendTransaction>> {
            Err(TypeqlError::UnexpectedAnswer {
                expected: "no transaction",
            })
        }

        async fn ping(&self) -> TypeqlResult<()> {
            Ok(())
        }

        async fn schema(&self) -> TypeqlResult<String> {
            Ok(String::new())
        }
    }

    fn schema() -> TypeqlDefinition {
        TypeqlPool::from_backend(Unreached).definition()
    }

    fn text(schema: &TypeqlDefinition) -> String {
        let query = schema.query().expect("definable").expect("not empty");
        if let Err(refusal) = typeql::parse_query(query.body()) {
            panic!("TypeQL refused:\n{}\n{refusal}", query.body());
        }
        query.body().to_owned()
    }

    #[test]
    fn relations_are_declared_before_the_entities_that_play_their_roles() {
        let schema = schema()
            .entity::<Person>()
            .entity::<Company>()
            .relation::<Employment>();
        assert_eq!(
            text(&schema),
            "define\n\
             attribute person-id, value string;\n\
             attribute person-name, value string;\n\
             attribute company-id, value string;\n\
             attribute employment-since, value integer;\n\
             relation employment, relates employee @card(1..1), relates employer @card(1..1), \
             relates witnesses @card(0..), owns employment-since @card(1..1);\n\
             entity person, owns person-id @key, owns person-name @card(1..1), \
             plays employment:employee, plays employment:witnesses;\n\
             entity company, owns company-id @key, plays employment:employer;"
        );
    }

    #[test]
    fn the_order_the_models_are_added_in_does_not_change_the_order_of_their_kinds() {
        let relation_first = schema().relation::<Employment>().entity::<Person>();
        let entity_first = schema().entity::<Person>().relation::<Employment>();
        let relation_at = |text: &str| text.find("relation employment").expect("a relation");
        let entity_at = |text: &str| text.find("entity person").expect("an entity");
        for schema in [relation_first, entity_first] {
            let text = text(&schema);
            assert!(relation_at(&text) < entity_at(&text), "{text}");
        }
    }

    /// A backend that answers its schema and opens no transaction.
    struct Holding(String);

    #[async_trait::async_trait]
    impl Backend for Holding {
        async fn begin(
            &self,
            _kind: TransactionKind,
            _options: &BeginOptions,
        ) -> TypeqlResult<Box<dyn BackendTransaction>> {
            Err(TypeqlError::UnexpectedAnswer {
                expected: "no transaction",
            })
        }

        async fn ping(&self) -> TypeqlResult<()> {
            Ok(())
        }

        async fn schema(&self) -> TypeqlResult<String> {
            Ok(self.0.clone())
        }
    }

    /// A function written by hand, with line breaks the grammar does not write back.
    struct HeadCount;

    impl TypeqlFunction for HeadCount {
        const NAME: &'static str = "head_count";

        fn definition() -> String {
            "fun head_count() -> integer:\nmatch $p isa person;\nreturn count;".to_owned()
        }
    }

    const PERSON: &str = "attribute person-id, value string; entity person, owns person-id @key;";

    async fn steps_over(live: &str) -> Vec<String> {
        let schema = TypeqlPool::from_backend(Holding(live.to_owned()))
            .definition()
            .function::<HeadCount>();
        let steps = schema.steps().await.expect("planned");
        steps.iter().map(|step| step.body().to_owned()).collect()
    }

    #[tokio::test]
    async fn a_function_the_database_does_not_have_is_defined() {
        assert_eq!(
            steps_over(&format!("define {PERSON}")).await,
            [format!("define\n{}", HeadCount::definition())]
        );
        assert_eq!(steps_over("").await.len(), 1, "an empty schema has none");
    }

    #[tokio::test]
    async fn a_function_the_database_has_as_written_is_left_alone() {
        let live = format!(
            "define {PERSON} fun head_count() -> integer: match $p isa person; return count;"
        );
        assert_eq!(steps_over(&live).await, Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_function_whose_text_differs_is_redefined() {
        let live = format!(
            "define {PERSON} fun head_count() -> integer: \
             match $p isa person, has person-id $i; return count;"
        );
        assert_eq!(
            steps_over(&live).await,
            [format!("redefine {}", HeadCount::definition())]
        );
    }

    #[tokio::test]
    async fn a_schema_that_cannot_be_read_has_every_function_defined_as_new() {
        assert_eq!(
            steps_over("this is not a schema").await,
            [format!("define\n{}", HeadCount::definition())]
        );
    }

    #[test]
    fn a_role_played_in_a_relation_that_was_not_added_is_declared_with_its_player() {
        let alone = text(&schema().entity::<Company>().entity::<Person>());
        assert_eq!(
            alone,
            "define\n\
             attribute company-id, value string;\n\
             attribute person-id, value string;\n\
             attribute person-name, value string;\n\
             relation employment, relates employer, relates employee, relates witnesses;\n\
             entity company, owns company-id @key, plays employment:employer;\n\
             entity person, owns person-id @key, owns person-name @card(1..1), \
             plays employment:employee, plays employment:witnesses;"
        );
        let together = text(&schema().entity::<Company>().relation::<Employment>());
        assert!(!together.contains("relates employer;"), "{together}");
    }

    #[test]
    fn one_entity_is_defined_with_the_roles_it_plays() {
        let query = crate::entity_ops::define_query::<Person>().expect("definable");
        assert_eq!(
            query.body(),
            "define\n\
             attribute person-id, value string;\n\
             attribute person-name, value string;\n\
             relation employment, relates employee, relates witnesses;\n\
             entity person, owns person-id @key, owns person-name @card(1..1), \
             plays employment:employee, plays employment:witnesses;"
        );
        let parsed = typeql::parse_query(query.body());
        assert!(parsed.is_ok(), "{parsed:?}");
    }

    #[test]
    fn a_model_added_twice_declares_its_attribute_types_once() {
        let text = text(&schema().entity::<Person>().entity::<Person>());
        assert_eq!(text.matches("attribute person-id").count(), 1, "{text}");
    }

    #[tokio::test]
    async fn a_schema_of_no_model_defines_nothing_and_opens_no_transaction() {
        assert_eq!(schema().query().expect("definable"), None);
        schema().define().await.expect("nothing to do");
    }

    #[tokio::test]
    async fn a_schema_with_a_model_is_run_in_a_transaction_of_the_pool() {
        let refused = schema()
            .relation::<Employment>()
            .define()
            .await
            .expect_err("the backend opens none");
        assert!(
            matches!(refused, TypeqlError::UnexpectedAnswer { .. }),
            "{refused:?}"
        );
    }
}
