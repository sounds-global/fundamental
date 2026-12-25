//! [`TypedbModel`]: a generated TypeDB entity or relation, and the test that stores it.

use std::collections::{BTreeMap, BTreeSet};

use super::{Field, FieldMark, ModelName, Player, Role};
use crate::typedb::ModelKind;
use crate::{CliError, CliResult};

/// A TypeDB model as `fun generate model --db typeql` writes it: an entity, or with roles a
/// relation, each role with the entity that plays it.
#[derive(Debug)]
pub(crate) struct TypedbModel<'a> {
    name: &'a ModelName,
    fields: &'a [Field],
    roles: Vec<(&'a Role, &'a Player)>,
}

impl<'a> TypedbModel<'a> {
    /// What the model `name` with `fields` and `roles` is: a relation when it has a role.
    pub(crate) const fn kind_of(roles: &[Role]) -> ModelKind {
        if roles.is_empty() {
            ModelKind::Entity
        } else {
            ModelKind::Relation
        }
    }

    /// Refuses fields and roles a TypeDB model of their kind cannot have, before anything is
    /// read or written.
    ///
    /// # Errors
    /// [`CliError::ModelOptionRefused`] for `@key` on an entity, `@unique` on a relation or two
    /// keys; [`CliError::InvalidField`] for an entity's field named `id`;
    /// [`CliError::InvalidRole`] for a role named as a field or another role is.
    pub(crate) fn check(fields: &[Field], roles: &[Role]) -> CliResult<()> {
        let refused = |option: &str, reason: &str| CliError::ModelOptionRefused {
            option: option.to_owned(),
            reason: reason.to_owned(),
        };
        let marked = |mark| {
            fields
                .iter()
                .filter(|field| field.mark() == Some(mark))
                .count()
        };
        match Self::kind_of(roles) {
            ModelKind::Entity if marked(FieldMark::Key) > 0 => Err(refused(
                "@key",
                "an entity's key is the `id` it is generated with; `@key` is the key of a relation, which has a `--role`",
            )),
            ModelKind::Entity => match fields.iter().find(|field| field.name() == "id") {
                Some(field) => Err(CliError::InvalidField {
                    spec: format!("{}:{}", field.name(), field.rust_type()),
                    reason: "an entity is generated with its `id`".to_owned(),
                }),
                None => Ok(()),
            },
            ModelKind::Relation if marked(FieldMark::Unique) > 0 => Err(refused(
                "@unique",
                "only an entity's field is unique; a relation's own key is marked `@key`",
            )),
            ModelKind::Relation if marked(FieldMark::Key) > 1 => {
                Err(refused("@key", "a relation has one key"))
            }
            ModelKind::Relation => distinct_roles(fields, roles),
        }
    }

    /// The model `name` with `fields`, and each of `roles` with its player, in order.
    pub(crate) fn new(
        name: &'a ModelName,
        fields: &'a [Field],
        roles: Vec<(&'a Role, &'a Player)>,
    ) -> Self {
        Self {
            name,
            fields,
            roles,
        }
    }

    /// Whether the model is an entity or a relation.
    pub(crate) fn kind(&self) -> ModelKind {
        if self.roles.is_empty() {
            ModelKind::Entity
        } else {
            ModelKind::Relation
        }
    }

    /// The path a player's `plays(…)` names the role `role` of this relation by, from a
    /// sibling module.
    pub(crate) fn role_path(&self, role: &Role) -> String {
        format!(
            "super::{}::{}::{}",
            self.name.snake(),
            self.name.type_name(),
            role.name()
        )
    }

    /// The `src/models/<snake>.rs` source.
    pub(crate) fn source(&self) -> String {
        match self.kind() {
            ModelKind::Entity => self.entity_source(),
            ModelKind::Relation => self.relation_source(),
        }
    }

    /// The `tests/<snake>.rs` source of the crate `package`: the model stored in a database of
    /// the test's own, in process, and read back.
    pub(crate) fn test_source(&self, package: &str) -> String {
        let (type_name, snake) = (self.name.type_name(), self.name.snake());
        let body = self.test_body();
        format!(
            "//! `{type_name}` is stored in TypeDB and read back, in a database of the test's own that\n\
             //! runs in this process: `cargo test -p {package} --features typeql --test {snake}`.\n\
             #![cfg(feature = \"typeql\")]\n\n\
             {uses}\n\
             #[tokio::test(flavor = \"multi_thread\")]\n\
             async fn {article}_{snake}_is_stored_and_read_back() -> Result<(), Box<dyn std::error::Error>> {{\n\
             \x20   let database = MemoryTypedb::new()?;\n\
             \x20   let pool = database.pool();\n\
             \x20   define(&pool).await?;\n\n\
             {body}\
             \x20   Ok(())\n\
             }}\n",
            uses = self.test_uses(&package.replace('-', "_"), &body),
            article = if snake.starts_with(['a', 'e', 'i', 'o', 'u']) {
                "an"
            } else {
                "a"
            },
        )
    }

    /// The body of the test: each player stored, then the model stored and read back.
    fn test_body(&self) -> String {
        let (type_name, snake) = (self.name.type_name(), self.name.snake());
        let players: String = self
            .roles
            .iter()
            .map(|(role, player)| player_value(role, player))
            .collect();
        let key = match self.kind() {
            ModelKind::Entity => format!("        id: {type_name}Id(Uuid::new_v4()),\n"),
            ModelKind::Relation => self.roles.iter().map(role_value).collect(),
        };
        let own: String = self
            .fields
            .iter()
            .map(|field| {
                let value = sample(field.rust_type(), field.name());
                format!("        {}: {value},\n", field.name())
            })
            .collect();
        let (repository, read_back) = match self.kind() {
            ModelKind::Entity => (
                "repository",
                format!("repository.find(&{snake}.id).await?, Some({snake})"),
            ),
            ModelKind::Relation => (
                "relations",
                format!("repository.all().await?, vec![{snake}]"),
            ),
        };
        format!(
            "{players}    let {snake} = {type_name} {{\n{key}{own}    }};\n\
             \x20   let repository = pool.{repository}::<{type_name}>();\n\
             \x20   repository.insert(&{snake}).await?;\n\n\
             \x20   assert_eq!({read_back});\n"
        )
    }

    /// The `use` lines of the test of the crate `krate` whose body is `body`, sorted.
    fn test_uses(&self, krate: &str, body: &str) -> String {
        let (type_name, snake) = (self.name.type_name(), self.name.snake());
        let mut imports: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        let own = imports.entry(snake).or_default();
        own.insert(type_name.to_owned());
        if self.roles.is_empty() {
            own.insert(format!("{type_name}Id"));
        }
        for (_, player) in &self.roles {
            let items = imports.entry(player.name().snake()).or_default();
            items.insert(player.name().type_name().to_owned());
            if player.id_inner().is_some() {
                items.insert(player.id_type().to_owned());
            }
        }
        let mut uses: Vec<String> = imports
            .iter()
            .map(|(module, items)| {
                let items: Vec<&str> = items.iter().map(String::as_str).collect();
                format!("use {krate}::models::{module}::{};\n", braced(&items))
            })
            .collect();
        uses.push(format!("use {krate}::models::typedb::define;\n"));
        uses.push("use fundamental::typeql_memory::MemoryTypedb;\n".to_owned());
        if body.contains("BTreeSet::") {
            uses.push("use std::collections::BTreeSet;\n".to_owned());
        }
        if body.contains("Uuid::") {
            uses.push("use uuid::Uuid;\n".to_owned());
        }
        uses.sort();
        uses.concat()
    }

    /// The source of an entity: its typed id, then the struct.
    fn entity_source(&self) -> String {
        let type_name = self.name.type_name();
        let mut uses = vec![
            "use fundamental::{Entity, Identifier};\n",
            "use uuid::Uuid;\n",
        ];
        if self.fields.iter().any(|field| names_set(field.rust_type())) {
            uses.insert(1, "use std::collections::BTreeSet;\n");
        }
        let mut out = format!(
            "//! The `{type_name}` entity.\n\n\
             {uses}\n\
             /// The id of a `{type_name}`. A `{type_name}Id` is the id of nothing else.\n\
             #[derive(Identifier, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]\n\
             #[identifier(no_sql, no_cql)]\n\
             pub struct {type_name}Id(pub Uuid);\n\n\
             /// The `{type_name}` entity.\n\
             #[derive(Entity, Debug, Clone, PartialEq)]\n\
             pub struct {type_name} {{\n\
             \x20   /// The id.\n\
             \x20   #[entity(id)]\n\
             \x20   pub id: {type_name}Id,\n",
            uses = uses.concat(),
        );
        out.push_str(&self.field_lines());
        out.push_str("}\n");
        out
    }

    /// The source of a relation: each role, then its own fields.
    fn relation_source(&self) -> String {
        let type_name = self.name.type_name();
        let mut imports: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        let mut roles = String::new();
        let mut set = self.fields.iter().any(|field| names_set(field.rust_type()));
        for (role, player) in &self.roles {
            let items = imports.entry(player.name().snake()).or_default();
            items.insert(player.name().type_name());
            if player.id_inner().is_some() {
                items.insert(player.id_type());
            }
            let field_type = role.cardinality().field_type(player.id_type());
            set |= names_set(&field_type);
            roles.push_str(&format!(
                "    /// The `{role}` role, played by a `{player}`.\n\
                 \x20   #[relation(role({player}))]\n\
                 \x20   pub {role}: {field_type},\n",
                role = role.name(),
                player = player.name().type_name(),
            ));
        }
        let mut uses = String::from("use fundamental::Relation;\n");
        if set {
            uses.push_str("use std::collections::BTreeSet;\n");
        }
        if self
            .roles
            .iter()
            .any(|(_, player)| player.id_type() == "Uuid")
        {
            uses.push_str("use uuid::Uuid;\n");
        }
        uses.push('\n');
        for (module, items) in &imports {
            let items: Vec<&str> = items.iter().copied().collect();
            uses.push_str(&format!("use super::{module}::{};\n", braced(&items)));
        }
        format!(
            "//! The `{type_name}` relation.\n\n\
             {uses}\n\
             /// The `{type_name}` relation.\n\
             #[derive(Relation, Debug, Clone, PartialEq)]\n\
             pub struct {type_name} {{\n\
             {roles}{fields}}}\n",
            fields = self.field_lines(),
        )
    }

    /// The model's own fields, each attribute on a line of its own above its field.
    fn field_lines(&self) -> String {
        let kind = self.kind().method();
        self.fields
            .iter()
            .map(|field| {
                let attribute = match field.mark() {
                    Some(FieldMark::Unique) => format!("    #[{kind}(unique)]\n"),
                    Some(FieldMark::Key) => format!("    #[{kind}(id)]\n"),
                    None => String::new(),
                };
                format!(
                    "    /// The `{name}` field.\n{attribute}    pub {name}: {ty},\n",
                    name = field.name(),
                    ty = field.rust_type()
                )
            })
            .collect()
    }
}

/// Refuses a role named as another role or a field of the relation is.
fn distinct_roles(fields: &[Field], roles: &[Role]) -> CliResult<()> {
    let mut seen: BTreeSet<&str> = fields.iter().map(Field::name).collect();
    for role in roles {
        if !seen.insert(role.name()) {
            return Err(CliError::InvalidRole {
                spec: format!("{}:{}", role.name(), role.player().type_name()),
                reason: format!("the relation already has a `{}`", role.name()),
            });
        }
    }
    Ok(())
}

/// `items` as a `use` names them: one bare, several in braces.
fn braced(items: &[&str]) -> String {
    match items {
        [only] => (*only).to_owned(),
        several => format!("{{{}}}", several.join(", ")),
    }
}

/// The line of a relation's test value that fills `role` from the player stored under its name.
fn role_value((role, player): &(&Role, &Player)) -> String {
    let id = format!("{}.{}.clone()", role.name(), player.id_field());
    format!(
        "        {}: {},\n",
        role.name(),
        role.cardinality().field_value(&id)
    )
}

/// Whether the type `written` names a `BTreeSet` it has to import.
fn names_set(written: &str) -> bool {
    written.contains("BTreeSet<") && !written.contains("::BTreeSet<")
}

/// A value of the type `written` for a test, told apart by `seed` where the type can hold it.
fn sample(written: &str, seed: &str) -> String {
    match written {
        "String" => format!("\"{seed}\".to_owned()"),
        "Uuid" | "uuid::Uuid" => "Uuid::new_v4()".to_owned(),
        _ => "Default::default()".to_owned(),
    }
}

/// The lines of a test that make the player of `role` and store it, under the role's name.
fn player_value(role: &Role, player: &Player) -> String {
    let (name, type_name) = (role.name(), player.name().type_name());
    let id = match player.id_inner() {
        Some(inner) => format!("{}({})", player.id_type(), sample(inner, name)),
        None => sample(player.id_type(), name),
    };
    let mut out = format!(
        "    let {name} = {type_name} {{\n        {}: {id},\n",
        player.id_field()
    );
    for (field, written) in player.fields() {
        out.push_str(&format!("        {field}: {},\n", sample(written, name)));
    }
    out.push_str(&format!(
        "    }};\n    pool.repository::<{type_name}>().insert(&{name}).await?;\n"
    ));
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use fundamental::core::Error as _;

    use super::*;

    fn name(name: &str) -> ModelName {
        ModelName::parse(name).unwrap()
    }

    fn fields(specs: &[&str]) -> Vec<Field> {
        specs
            .iter()
            .map(|spec| Field::parse(spec).unwrap())
            .collect()
    }

    fn roles(specs: &[&str]) -> Vec<Role> {
        specs
            .iter()
            .map(|spec| Role::parse(spec).unwrap())
            .collect()
    }

    /// The entity `type_name` as this generator writes it, read back as a player.
    fn player(type_name: &str, specs: &[&str]) -> Player {
        let name = name(type_name);
        let fields = fields(specs);
        let source = TypedbModel::new(&name, &fields, Vec::new()).source();
        Player::parse(&name, Path::new("person.rs"), source).unwrap()
    }

    #[test]
    fn an_entity_has_a_typed_id_and_each_attribute_above_its_field() {
        let (name, fields) = (
            name("Person"),
            fields(&["name:String", "email:String@unique", "age:Option<i64>"]),
        );
        let source = TypedbModel::new(&name, &fields, Vec::new()).source();
        assert_eq!(
            source,
            "//! The `Person` entity.\n\n\
             use fundamental::{Entity, Identifier};\n\
             use uuid::Uuid;\n\n\
             /// The id of a `Person`. A `PersonId` is the id of nothing else.\n\
             #[derive(Identifier, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]\n\
             #[identifier(no_sql, no_cql)]\n\
             pub struct PersonId(pub Uuid);\n\n\
             /// The `Person` entity.\n\
             #[derive(Entity, Debug, Clone, PartialEq)]\n\
             pub struct Person {\n\
             \x20   /// The id.\n\
             \x20   #[entity(id)]\n\
             \x20   pub id: PersonId,\n\
             \x20   /// The `name` field.\n\
             \x20   pub name: String,\n\
             \x20   /// The `email` field.\n\
             \x20   #[entity(unique)]\n\
             \x20   pub email: String,\n\
             \x20   /// The `age` field.\n\
             \x20   pub age: Option<i64>,\n\
             }\n"
        );
        syn::parse_file(&source).expect("the entity is Rust");
    }

    #[test]
    fn an_entity_with_a_set_of_values_imports_the_set() {
        let (name, fields) = (name("Person"), fields(&["skills:BTreeSet<String>"]));
        let source = TypedbModel::new(&name, &fields, Vec::new()).source();
        assert!(
            source.contains(
                "use fundamental::{Entity, Identifier};\nuse std::collections::BTreeSet;\nuse uuid::Uuid;\n"
            ),
            "{source}"
        );
    }

    #[test]
    fn a_relation_has_each_role_typed_by_its_players_id_then_its_own_fields() {
        let (person, company) = (player("Person", &["name:String"]), player("Company", &[]));
        let (name, fields) = (
            name("Employment"),
            fields(&["number:String@key", "since:i64"]),
        );
        let roles = roles(&[
            "employee:Person",
            "employer:Company",
            "witnesses:BTreeSet<Person>",
        ]);
        let model = TypedbModel::new(
            &name,
            &fields,
            vec![
                (&roles[0], &person),
                (&roles[1], &company),
                (&roles[2], &person),
            ],
        );
        assert_eq!(model.kind(), ModelKind::Relation);
        assert_eq!(
            model.role_path(&roles[0]),
            "super::employment::Employment::employee"
        );
        let source = model.source();
        assert_eq!(
            source,
            "//! The `Employment` relation.\n\n\
             use fundamental::Relation;\n\
             use std::collections::BTreeSet;\n\n\
             use super::company::{Company, CompanyId};\n\
             use super::person::{Person, PersonId};\n\n\
             /// The `Employment` relation.\n\
             #[derive(Relation, Debug, Clone, PartialEq)]\n\
             pub struct Employment {\n\
             \x20   /// The `employee` role, played by a `Person`.\n\
             \x20   #[relation(role(Person))]\n\
             \x20   pub employee: PersonId,\n\
             \x20   /// The `employer` role, played by a `Company`.\n\
             \x20   #[relation(role(Company))]\n\
             \x20   pub employer: CompanyId,\n\
             \x20   /// The `witnesses` role, played by a `Person`.\n\
             \x20   #[relation(role(Person))]\n\
             \x20   pub witnesses: BTreeSet<PersonId>,\n\
             \x20   /// The `number` field.\n\
             \x20   #[relation(id)]\n\
             \x20   pub number: String,\n\
             \x20   /// The `since` field.\n\
             \x20   pub since: i64,\n\
             }\n"
        );
        syn::parse_file(&source).expect("the relation is Rust");
    }

    #[test]
    fn an_entitys_test_stores_it_in_process_and_finds_it_by_its_id() {
        let (name, fields) = (name("Person"), fields(&["name:String", "age:Option<i64>"]));
        let test = TypedbModel::new(&name, &fields, Vec::new()).test_source("domain-acme");
        assert_eq!(
            test,
            "//! `Person` is stored in TypeDB and read back, in a database of the test's own that\n\
             //! runs in this process: `cargo test -p domain-acme --features typeql --test person`.\n\
             #![cfg(feature = \"typeql\")]\n\n\
             use domain_acme::models::person::{Person, PersonId};\n\
             use domain_acme::models::typedb::define;\n\
             use fundamental::typeql_memory::MemoryTypedb;\n\
             use uuid::Uuid;\n\n\
             #[tokio::test(flavor = \"multi_thread\")]\n\
             async fn a_person_is_stored_and_read_back() -> Result<(), Box<dyn std::error::Error>> {\n\
             \x20   let database = MemoryTypedb::new()?;\n\
             \x20   let pool = database.pool();\n\
             \x20   define(&pool).await?;\n\n\
             \x20   let person = Person {\n\
             \x20       id: PersonId(Uuid::new_v4()),\n\
             \x20       name: \"name\".to_owned(),\n\
             \x20       age: Default::default(),\n\
             \x20   };\n\
             \x20   let repository = pool.repository::<Person>();\n\
             \x20   repository.insert(&person).await?;\n\n\
             \x20   assert_eq!(repository.find(&person.id).await?, Some(person));\n\
             \x20   Ok(())\n\
             }\n"
        );
        syn::parse_file(&test).expect("the test is Rust");
    }

    #[test]
    fn a_relations_test_stores_a_player_for_each_role_first() {
        let (person, company) = (player("Person", &["name:String"]), player("Company", &[]));
        let (name, fields) = (name("Employment"), fields(&["since:i64"]));
        let roles = roles(&["employee:Person", "employer:Option<Company>"]);
        let test = TypedbModel::new(
            &name,
            &fields,
            vec![(&roles[0], &person), (&roles[1], &company)],
        )
        .test_source("domain_acme");
        assert!(
            test.contains("async fn an_employment_is_stored_and_read_back()"),
            "{test}"
        );
        assert!(
            test.contains(
                "use domain_acme::models::company::{Company, CompanyId};\n\
                 use domain_acme::models::employment::Employment;\n\
                 use domain_acme::models::person::{Person, PersonId};\n\
                 use domain_acme::models::typedb::define;\n"
            ),
            "{test}"
        );
        assert!(
            test.contains(
                "    let employee = Person {\n\
                 \x20       id: PersonId(Uuid::new_v4()),\n\
                 \x20       name: \"employee\".to_owned(),\n\
                 \x20   };\n\
                 \x20   pool.repository::<Person>().insert(&employee).await?;\n\
                 \x20   let employer = Company {\n\
                 \x20       id: CompanyId(Uuid::new_v4()),\n\
                 \x20   };\n\
                 \x20   pool.repository::<Company>().insert(&employer).await?;\n\
                 \x20   let employment = Employment {\n\
                 \x20       employee: employee.id.clone(),\n\
                 \x20       employer: Some(employer.id.clone()),\n\
                 \x20       since: Default::default(),\n\
                 \x20   };\n\
                 \x20   let repository = pool.relations::<Employment>();\n\
                 \x20   repository.insert(&employment).await?;\n\n\
                 \x20   assert_eq!(repository.all().await?, vec![employment]);\n"
            ),
            "{test}"
        );
        syn::parse_file(&test).expect("the test is Rust");
    }

    #[test]
    fn a_key_on_an_entity_and_a_unique_field_on_a_relation_are_refused() {
        let key = TypedbModel::check(&fields(&["number:String@key"]), &[]).unwrap_err();
        assert_eq!(key.error_code(), "CLI_113");
        assert!(
            key.to_string().starts_with("`@key` does not apply here"),
            "{key}"
        );

        let unique = TypedbModel::check(&fields(&["email:String@unique"]), &roles(&["a:Person"]))
            .unwrap_err();
        assert_eq!(unique.error_code(), "CLI_113");
        assert!(unique.to_string().contains("marked `@key`"), "{unique}");

        let two = TypedbModel::check(
            &fields(&["a:String@key", "b:String@key"]),
            &roles(&["c:Person"]),
        )
        .unwrap_err();
        assert!(two.to_string().ends_with("a relation has one key"), "{two}");
    }

    #[test]
    fn an_entity_field_named_id_and_a_role_named_twice_are_refused() {
        let id = TypedbModel::check(&fields(&["id:String"]), &[]).unwrap_err();
        assert_eq!(id.error_code(), "CLI_013");

        let twice = TypedbModel::check(&fields(&["since:i64"]), &roles(&["a:Person", "a:Company"]))
            .unwrap_err();
        assert_eq!(twice.error_code(), "CLI_114");
        let as_field =
            TypedbModel::check(&fields(&["since:i64"]), &roles(&["since:Person"])).unwrap_err();
        assert_eq!(
            as_field.to_string(),
            "Invalid role 'since:Person': the relation already has a `since`"
        );
    }

    #[test]
    fn what_a_model_can_have_passes_the_check() {
        TypedbModel::check(&fields(&["email:String@unique"]), &[]).unwrap();
        TypedbModel::check(&fields(&["number:String@key"]), &roles(&["a:Person"])).unwrap();
    }
}
