//! [`Player`]: the entity that plays a role of a generated relation, read from its source.

use std::fs;
use std::path::{Path, PathBuf};

use proc_macro2::LineColumn;
use syn::spanned::Spanned as _;
use syn::{Attribute, Fields, Item, ItemStruct, Type};
use tracing::{debug, instrument};

use super::ModelName;
use crate::{CliError, CliResult};

/// A `#[derive(Entity)]` struct of the crate a relation goes into, as the relation needs to
/// know it: where it is, how its id is typed, and its other fields, which a test fills in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Player {
    name: ModelName,
    path: PathBuf,
    source: String,
    id_field: String,
    id_type: String,
    id_inner: Option<String>,
    fields: Vec<(String, String)>,
}

impl Player {
    /// The entity `name`, read from `<models>/<snake>.rs`.
    ///
    /// # Errors
    /// [`CliError::UnknownPlayer`] when the file is not there, is not Rust, or holds no such
    /// struct with an `#[entity(id)]` field.
    #[instrument(skip_all, fields(player = name.type_name(), models = %models.display()))]
    pub(crate) fn read(models: &Path, name: &ModelName) -> CliResult<Self> {
        let path = models.join(format!("{}.rs", name.snake()));
        let source = fs::read_to_string(&path)
            .map_err(|error| unknown(name, &path, &format!("the file cannot be read ({error})")))?;
        Self::parse(name, &path, source)
    }

    /// The entity `name` in `source`, the text of the file at `path`.
    ///
    /// # Errors
    /// [`CliError::UnknownPlayer`] as [`Self::read`] gives it.
    pub(crate) fn parse(name: &ModelName, path: &Path, source: String) -> CliResult<Self> {
        let file = syn::parse_file(&source)
            .map_err(|error| unknown(name, path, &format!("the file is not Rust ({error})")))?;
        let entity = struct_named(&file.items, name.type_name()).ok_or_else(|| {
            unknown(
                name,
                path,
                &format!("it declares no `struct {}`", name.type_name()),
            )
        })?;
        let Fields::Named(named) = &entity.fields else {
            return Err(unknown(name, path, "the struct has no named fields"));
        };
        let mut id = None;
        let mut fields = Vec::new();
        for field in &named.named {
            let (Some(ident), written) = (&field.ident, type_text(&field.ty)) else {
                continue;
            };
            if field.attrs.iter().any(|attr| marks(attr, "entity", "id")) {
                id = Some((ident.to_string(), written));
            } else {
                fields.push((ident.to_string(), written));
            }
        }
        let (id_field, id_type) =
            id.ok_or_else(|| unknown(name, path, "the struct has no `#[entity(id)]` field"))?;
        let id_inner = struct_named(&file.items, &id_type).and_then(newtype_inner);
        debug!(id_type, ?id_inner, "read the player");
        Ok(Self {
            name: name.clone(),
            path: path.to_path_buf(),
            source,
            id_field,
            id_type,
            id_inner,
            fields,
        })
    }

    /// The entity's name.
    pub(crate) fn name(&self) -> &ModelName {
        &self.name
    }

    /// The file the entity was read from.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The file's text, with every role [`Self::play`] added.
    pub(crate) fn source(&self) -> &str {
        &self.source
    }

    /// The name of the entity's `#[entity(id)]` field.
    pub(crate) fn id_field(&self) -> &str {
        &self.id_field
    }

    /// The type of the entity's id, as its field writes it.
    pub(crate) fn id_type(&self) -> &str {
        &self.id_type
    }

    /// The type the id wraps, when the id is a tuple struct of the entity's own file.
    pub(crate) fn id_inner(&self) -> Option<&str> {
        self.id_inner.as_deref()
    }

    /// The entity's fields but its id, each with its type as written.
    pub(crate) fn fields(&self) -> &[(String, String)] {
        &self.fields
    }

    /// Declares that the entity plays `role`, a path such as
    /// `super::employment::Employment::employee`, in its `#[entity(plays(…))]`: added to the
    /// list it has, to the `#[entity(…)]` it has, or as an attribute of its own above the
    /// struct. `false` when the source names the role already, and nothing changes.
    ///
    /// # Errors
    /// [`CliError::UnknownPlayer`] when the struct is no longer found where it was read.
    pub(crate) fn play(&mut self, role: &str) -> CliResult<bool> {
        if self.source.contains(role) {
            debug!(role, "the entity plays the role already; kept");
            return Ok(false);
        }
        let edit = syn::parse_file(&self.source)
            .ok()
            .and_then(|file| {
                let entity = struct_named(&file.items, self.name.type_name())?;
                plays_edit(&self.source, entity, role)
            })
            .ok_or_else(|| {
                unknown(
                    &self.name,
                    &self.path,
                    "its struct cannot be given the role it plays",
                )
            })?;
        let (start, end, text) = edit;
        self.source.replace_range(start..end, &text);
        debug!(role, "the entity now plays the role");
        Ok(true)
    }
}

/// The [`CliError::UnknownPlayer`] for `name`, looked for at `path`.
fn unknown(name: &ModelName, path: &Path, reason: &str) -> CliError {
    CliError::UnknownPlayer {
        player: name.type_name().to_owned(),
        path: path.display().to_string(),
        reason: reason.to_owned(),
    }
}

/// The top-level struct `name` among `items`.
fn struct_named<'i>(items: &'i [Item], name: &str) -> Option<&'i ItemStruct> {
    items.iter().find_map(|item| match item {
        Item::Struct(found) if found.ident == name => Some(found),
        _ => None,
    })
}

/// The type a tuple struct of one field wraps.
fn newtype_inner(item: &ItemStruct) -> Option<String> {
    match &item.fields {
        Fields::Unnamed(fields) if fields.unnamed.len() == 1 => {
            fields.unnamed.first().map(|field| type_text(&field.ty))
        }
        _ => None,
    }
}

/// Whether `attr` is `#[<name>(…)]` with `mark` among its arguments.
fn marks(attr: &Attribute, name: &str, mark: &str) -> bool {
    if !attr.path().is_ident(name) {
        return false;
    }
    let mut found = false;
    // Arguments this does not read (`plays(…)`, `range(…)`) end the parse; what was seen stands.
    let _unread = attr.parse_nested_meta(|meta| {
        found |= meta.path.is_ident(mark);
        Ok(())
    });
    found
}

/// A type as its last path segment writes it: `PersonId`, `Uuid`, `String`; `_` for a type
/// that is no path, or has generic arguments, which a test fills with its default.
fn type_text(ty: &Type) -> String {
    match ty {
        Type::Path(path) => path
            .path
            .segments
            .last()
            .filter(|segment| segment.arguments.is_none())
            .map_or_else(|| "_".to_owned(), |segment| segment.ident.to_string()),
        _ => "_".to_owned(),
    }
}

/// The edit that makes `entity`, a struct of `source`, play `role`: the bytes to replace and
/// what replaces them.
fn plays_edit(source: &str, entity: &ItemStruct, role: &str) -> Option<(usize, usize, String)> {
    let Some(attr) = entity
        .attrs
        .iter()
        .find(|attr| attr.path().is_ident("entity"))
    else {
        // No `#[entity(…)]` yet: one of its own, on the line above the struct.
        let line = entity.struct_token.span().start().line;
        let at = offset_of(source, LineColumn { line, column: 0 })?;
        return Some((at, at, format!("#[entity(plays({role}))]\n")));
    };
    let start = offset_of(source, attr.span().start())?;
    let end = offset_of(source, attr.span().end())?;
    let written = source.get(start..end)?;
    let Some(list) = written.find("plays(") else {
        let open = written.find('(')? + 1;
        return Some((start + open, start + open, format!("plays({role}), ")));
    };
    let inner_start = list + "plays(".len();
    let inner_len = closing(written.get(inner_start..)?)?;
    let mut roles: Vec<&str> = written
        .get(inner_start..inner_start + inner_len)?
        .split(',')
        .map(str::trim)
        .filter(|listed| !listed.is_empty())
        .collect();
    roles.push(role);
    Some((
        start + inner_start,
        start + inner_start + inner_len,
        roles.join(", "),
    ))
}

/// Where the parenthesis open before `text` closes.
fn closing(text: &str) -> Option<usize> {
    let mut depth = 0_usize;
    for (at, character) in text.char_indices() {
        match character {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(at),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The byte of `source` at `position`, a line counted from one and a column in characters.
fn offset_of(source: &str, position: LineColumn) -> Option<usize> {
    let mut offset = 0;
    for (index, line) in source.split_inclusive('\n').enumerate() {
        if index + 1 == position.line {
            let within = line
                .char_indices()
                .nth(position.column)
                .map_or(line.len(), |(at, _)| at);
            return Some(offset + within);
        }
        offset += line.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;

    const PERSON: &str = "\
//! The `Person` entity.

use fundamental::{Entity, Identifier};
use uuid::Uuid;

/// The id of a `Person`.
#[derive(Identifier, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[identifier(no_sql, no_cql)]
pub struct PersonId(pub Uuid);

/// The `Person` entity.
#[derive(Entity, Debug, Clone, PartialEq)]
pub struct Person {
    /// The id.
    #[entity(id)]
    pub id: PersonId,
    /// The `name` field.
    pub name: String,
    /// The `nickname` field.
    pub nickname: Option<String>,
}
";

    fn person(source: &str) -> CliResult<Player> {
        Player::parse(
            &ModelName::parse("Person").unwrap(),
            Path::new("domain/acme/src/models/person.rs"),
            source.to_owned(),
        )
    }

    #[test]
    fn a_generated_entity_is_read_with_its_id_and_its_other_fields() {
        let player = person(PERSON).unwrap();
        assert_eq!(player.id_field(), "id");
        assert_eq!(player.id_type(), "PersonId");
        assert_eq!(player.id_inner(), Some("Uuid"));
        assert_eq!(
            player.fields(),
            [
                ("name".to_owned(), "String".to_owned()),
                ("nickname".to_owned(), "_".to_owned())
            ]
        );
    }

    #[test]
    fn an_id_of_a_plain_type_wraps_nothing() {
        let source =
            "#[derive(Entity)]\npub struct Person {\n    #[entity(id)]\n    pub id: String,\n}\n";
        let player = person(source).unwrap();
        assert_eq!(player.id_type(), "String");
        assert_eq!(player.id_inner(), None);
    }

    #[test]
    fn a_file_without_the_struct_is_an_unknown_player_saying_how_to_make_it() {
        let err = person("pub struct Company;\n").unwrap_err();
        assert_eq!(err.error_code(), "CLI_115");
        assert_eq!(
            err.to_string(),
            "`Person` is no entity in domain/acme/src/models/person.rs: it declares no `struct Person`. Generate it first with `fun generate model Person --db typeql`"
        );
    }

    #[test]
    fn a_struct_without_an_id_is_an_unknown_player() {
        let err = person("pub struct Person {\n    pub name: String,\n}\n").unwrap_err();
        assert!(
            matches!(&err, CliError::UnknownPlayer { reason, .. } if reason == "the struct has no `#[entity(id)]` field"),
            "{err:?}"
        );
    }

    #[test]
    fn a_missing_file_is_an_unknown_player() {
        let dir = tempfile::tempdir().unwrap();
        let err = Player::read(dir.path(), &ModelName::parse("Person").unwrap()).unwrap_err();
        assert_eq!(err.error_code(), "CLI_115");
        assert!(err.to_string().contains("the file cannot be read"), "{err}");
    }

    #[test]
    fn the_first_role_is_an_attribute_of_its_own_above_the_struct() {
        let mut player = person(PERSON).unwrap();
        assert!(
            player
                .play("super::employment::Employment::employee")
                .unwrap()
        );
        assert!(
            player.source().contains(
                "#[derive(Entity, Debug, Clone, PartialEq)]\n#[entity(plays(super::employment::Employment::employee))]\npub struct Person {\n"
            ),
            "{}",
            player.source()
        );
        syn::parse_file(player.source()).expect("the entity is Rust");
    }

    #[test]
    fn a_later_role_joins_the_list_whichever_way_it_is_written() {
        let mut player = person(PERSON).unwrap();
        player
            .play("super::employment::Employment::employee")
            .unwrap();
        player.play("super::contract::Contract::witnesses").unwrap();
        assert!(
            player.source().contains(
                "#[entity(plays(super::employment::Employment::employee, super::contract::Contract::witnesses))]\n"
            ),
            "{}",
            player.source()
        );

        let spread = PERSON.replace(
            "pub struct Person {",
            "#[entity(plays(\n    Employment::employee as employments,\n    Contract::employee,\n))]\npub struct Person {",
        );
        let mut player = person(&spread).unwrap();
        player.play("super::mentoring::Mentoring::mentor").unwrap();
        assert!(
            player.source().contains(
                "#[entity(plays(Employment::employee as employments, Contract::employee, super::mentoring::Mentoring::mentor))]\n"
            ),
            "{}",
            player.source()
        );
    }

    #[test]
    fn an_entity_attribute_without_roles_gains_them_first() {
        let labelled = PERSON.replace(
            "pub struct Person {",
            "#[entity(label = \"human\")]\npub struct Person {",
        );
        let mut player = person(&labelled).unwrap();
        player
            .play("super::employment::Employment::employee")
            .unwrap();
        assert!(
            player.source().contains(
                "#[entity(plays(super::employment::Employment::employee), label = \"human\")]\n"
            ),
            "{}",
            player.source()
        );
    }

    #[test]
    fn a_role_the_entity_already_plays_changes_nothing() {
        let mut player = person(PERSON).unwrap();
        player
            .play("super::employment::Employment::employee")
            .unwrap();
        let once = player.source().to_owned();
        assert!(
            !player
                .play("super::employment::Employment::employee")
                .unwrap()
        );
        assert_eq!(player.source(), once);
    }
}
