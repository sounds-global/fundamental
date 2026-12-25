//! Reading schema text into a [`SchemaModel`], through the official TypeQL parser.

use fundamental_core::model::typeql::{Cardinality, ValueType};
use tracing::warn;
use typeql::annotation::{Annotation, Cardinality as CardAnnotation, CardinalityRange};
use typeql::query::QueryStructure;
use typeql::query::schema::SchemaQuery;
use typeql::schema::definable::Type;
use typeql::schema::definable::type_::{Capability, CapabilityBase};
use typeql::type_::NamedType;
use typeql::value::{TimeZone, ValueLiteral};
use typeql::{Definable, Label, TypeRef, TypeRefAny};

use super::attribute_model::AttributeModel;
use super::constraints::Constraints;
use super::dialect::Dialect;
use super::object_kind::ObjectKind;
use super::object_model::ObjectModel;
use super::owns_model::OwnsModel;
use super::role_model::RoleModel;
use super::server_spelling::server_spelling;
use super::{SchemaModel, TypeqlMigrationError};

/// Every value type TypeQL names.
const VALUE_TYPES: [ValueType; 9] = [
    ValueType::Boolean,
    ValueType::Integer,
    ValueType::Double,
    ValueType::Decimal,
    ValueType::String,
    ValueType::Date,
    ValueType::Datetime,
    ValueType::DatetimeTz,
    ValueType::Duration,
];

type Parsed<T> = Result<T, TypeqlMigrationError>;

/// The model of the `define` query `text`, whose literals are spelled in `dialect`. See
/// [`SchemaModel::parse`] and [`SchemaModel::parse_live`].
pub(crate) fn parse_schema(text: &str, dialect: Dialect) -> Parsed<SchemaModel> {
    let body = match dialect {
        Dialect::Written => without_comments(text),
        // The server prints no comment, and prints a line break of a string as one: a line
        // that starts with `#` may be the rest of a value.
        Dialect::Printed => text.to_owned(),
    };
    if body.trim().is_empty() {
        return Ok(SchemaModel::default());
    }
    let query = typeql::parse_query(&body).map_err(|error| unparsable(error.to_string()))?;
    let QueryStructure::Schema(SchemaQuery::Define(define)) = query.into_structure() else {
        return Err(unparsable("it is not a `define` query"));
    };
    let mut model = SchemaModel::default();
    for definable in &define.definables {
        match definable {
            Definable::TypeDeclaration(declared) => declare(&mut model, declared)?,
            Definable::Function(function) => {
                let name = function.signature.ident.as_str_unchecked().to_owned();
                model.functions.insert(name, function.to_string());
            }
            Definable::Struct(declared) => {
                warn!(declared = %declared, "a struct in the schema is not modelled; left out");
            }
            other => return Err(unparsable(format!("`{other}` declares no type"))),
        }
    }
    Ok(spelled(model, dialect))
}

/// `model`, read from `dialect` text, with each constraint's literals in the one spelling a
/// model holds.
fn spelled(mut model: SchemaModel, dialect: Dialect) -> SchemaModel {
    let of_attributes = model
        .attributes
        .values_mut()
        .map(|attribute| &mut attribute.constraints);
    let of_ownerships = model
        .objects
        .values_mut()
        .flat_map(|object| object.owns.values_mut())
        .map(|owned| &mut owned.constraints);
    for constraints in of_attributes.chain(of_ownerships) {
        *constraints = std::mem::take(constraints).read(dialect);
    }
    model
}

/// `text` without its `#` comment lines.
pub(crate) fn without_comments(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .fold(String::with_capacity(text.len()), |mut kept, line| {
            kept.push_str(line);
            kept.push('\n');
            kept
        })
}

fn unparsable(reason: impl Into<String>) -> TypeqlMigrationError {
    TypeqlMigrationError::Unparsable {
        reason: reason.into(),
    }
}

fn label_of(label: &Label) -> String {
    label.ident.as_str_unchecked().to_owned()
}

/// The label a capability names, which must be a plain one: no list, no variable.
fn plain(named: &TypeRefAny, owner: &str) -> Parsed<String> {
    match named {
        TypeRefAny::Type(TypeRef::Label(label)) => Ok(label_of(label)),
        other => Err(unparsable(format!(
            "`{owner}` names `{other}`, which is not a plain label"
        ))),
    }
}

/// Adds what `declared` says to `model`, under its label.
fn declare(model: &mut SchemaModel, declared: &Type) -> Parsed<()> {
    let label = label_of(&declared.label);
    let kind = declared.kind.as_ref().map(ToString::to_string);
    let is_attribute = match kind.as_deref() {
        Some("attribute") => true,
        Some("entity" | "relation") => false,
        None if model.declares(&label) => model.attributes.contains_key(&label),
        _ => {
            return Err(unparsable(format!(
                "`{label}` is declared without saying whether it is an entity, a relation or \
                 an attribute type"
            )));
        }
    };
    if is_attribute {
        let attribute = model
            .attributes
            .entry(label.clone())
            .or_insert_with(AttributeModel::bare);
        return declare_attribute(attribute, &label, declared);
    }
    let kind = match kind.as_deref() {
        Some("relation") => Some(ObjectKind::Relation),
        Some(_) => Some(ObjectKind::Entity),
        None => None,
    };
    let object = model
        .objects
        .entry(label.clone())
        .or_insert_with(|| ObjectModel::bare(kind.unwrap_or(ObjectKind::Entity)));
    declare_object(object, &label, declared)
}

fn declare_attribute(model: &mut AttributeModel, label: &str, declared: &Type) -> Parsed<()> {
    for annotation in &declared.annotations {
        match annotation {
            Annotation::Abstract(_) => model.is_abstract = true,
            Annotation::Independent(_) => model.independent = true,
            other => return Err(not_modelled(other, label)),
        }
    }
    for capability in &declared.capabilities {
        match &capability.base {
            CapabilityBase::Sub(sub) => model.sub = Some(label_of(&sub.supertype_label)),
            CapabilityBase::ValueType(value) => {
                model.value = Some(value_type(&value.value_type, label)?);
                let annotations = &capability.annotations;
                let stray = annotations
                    .iter()
                    .find(|annotation| !constrain(&mut model.constraints, annotation));
                if let Some(stray) = stray {
                    return Err(not_modelled(stray, label));
                }
            }
            other => {
                return Err(unparsable(format!(
                    "the attribute type `{label}` declares `{other}`"
                )));
            }
        }
    }
    Ok(())
}

fn declare_object(model: &mut ObjectModel, label: &str, declared: &Type) -> Parsed<()> {
    for annotation in &declared.annotations {
        match annotation {
            Annotation::Abstract(_) => model.is_abstract = true,
            other => return Err(not_modelled(other, label)),
        }
    }
    for capability in &declared.capabilities {
        declare_capability(model, label, capability)?;
    }
    Ok(())
}

fn declare_capability(model: &mut ObjectModel, label: &str, capability: &Capability) -> Parsed<()> {
    match &capability.base {
        CapabilityBase::Sub(sub) => model.sub = Some(label_of(&sub.supertype_label)),
        CapabilityBase::Owns(owns) => {
            let attribute = plain(&owns.owned, label)?;
            let owned = owns_of(&capability.annotations, label)?;
            model.owns.insert(attribute, owned);
        }
        CapabilityBase::Plays(plays) => {
            if let Some(annotation) = capability.annotations.first() {
                return Err(not_modelled(annotation, label));
            }
            model
                .plays
                .insert((label_of(&plays.role.scope), label_of(&plays.role.name)));
        }
        CapabilityBase::Relates(relates) => {
            let name = plain(&relates.related, label)?;
            let specialises = relates
                .specialised
                .as_ref()
                .map(|specialised| plain(specialised, label))
                .transpose()?;
            let role = role_of(specialises, &capability.annotations, label)?;
            model.relates.insert(name, role);
        }
        other => return Err(unparsable(format!("`{label}` declares `{other}`"))),
    }
    Ok(())
}

fn owns_of(annotations: &[Annotation], owner: &str) -> Parsed<OwnsModel> {
    let mut owns = OwnsModel {
        cardinality: OwnsModel::DEFAULT_CARDINALITY,
        key: false,
        unique: false,
        constraints: Constraints::default(),
    };
    for annotation in annotations {
        match annotation {
            Annotation::Key(_) => owns.key = true,
            Annotation::Unique(_) => owns.unique = true,
            Annotation::Cardinality(card) => owns.cardinality = cardinality(card)?,
            other if constrain(&mut owns.constraints, other) => {}
            other => return Err(not_modelled(other, owner)),
        }
    }
    Ok(owns.normalised())
}

fn role_of(
    specialises: Option<String>,
    annotations: &[Annotation],
    relation: &str,
) -> Parsed<RoleModel> {
    let mut role = RoleModel {
        specialises,
        is_abstract: false,
        cardinality: RoleModel::DEFAULT_CARDINALITY,
    };
    for annotation in annotations {
        match annotation {
            Annotation::Abstract(_) => role.is_abstract = true,
            Annotation::Cardinality(card) => role.cardinality = cardinality(card)?,
            other => return Err(not_modelled(other, relation)),
        }
    }
    Ok(role)
}

fn not_modelled(annotation: &Annotation, label: &str) -> TypeqlMigrationError {
    unparsable(format!("`{annotation}` on `{label}` is not modelled"))
}

/// Records `annotation` when it is a value constraint, and says whether it was one.
fn constrain(constraints: &mut Constraints, annotation: &Annotation) -> bool {
    match annotation {
        Annotation::Regex(regex) => {
            // As the server reads it: `\"` is a quote and every other backslash stays.
            let pattern = regex.regex.unescape_regex().unwrap_or_else(|_| {
                let quoted = regex.regex.value.as_str();
                quoted
                    .get(1..quoted.len().saturating_sub(1))
                    .unwrap_or_default()
                    .to_owned()
            });
            constraints.regex = Some(pattern);
        }
        Annotation::Values(values) => {
            constraints.values = Some(values.values.iter().map(literal_text).collect());
        }
        Annotation::Range(range) => {
            let bound = |literal: &Option<typeql::Literal>| literal.as_ref().map(literal_text);
            constraints.range = Some((bound(&range.min), bound(&range.max)));
        }
        _ => return false,
    }
    true
}

/// The text of `literal`: a string as the schema text holds it, for its dialect to read, and
/// any other value in the server's spelling of it.
///
/// The parser's own `Display` is not the text it read: it writes a zoned date and time
/// without the space before its zone, which is no literal.
fn literal_text(literal: &typeql::Literal) -> String {
    server_spelling(&literal.inner).unwrap_or_else(|| match &literal.inner {
        // One whose zone this build does not know, as it was written.
        ValueLiteral::DateTimeTz(zoned) if matches!(zoned.timezone, TimeZone::IANA(_)) => {
            format!("{}{} {}", zoned.date, zoned.time, zoned.timezone)
        }
        _ => literal.to_string(),
    })
}

fn cardinality(annotation: &CardAnnotation) -> Parsed<Cardinality> {
    let number = |text: &str| {
        text.parse::<u64>()
            .map_err(|_| unparsable(format!("`{annotation}` holds a bound that is no number")))
    };
    Ok(match &annotation.range {
        CardinalityRange::Exact(exact) => {
            let exact = number(&exact.value)?;
            Cardinality {
                min: exact,
                max: Some(exact),
            }
        }
        CardinalityRange::Range(min, max) => Cardinality {
            min: number(&min.value)?,
            max: max.as_ref().map(|max| number(&max.value)).transpose()?,
        },
    })
}

fn value_type(named: &NamedType, label: &str) -> Parsed<ValueType> {
    let name = named.to_string();
    VALUE_TYPES
        .into_iter()
        .find(|value| value.as_typeql() == name)
        .ok_or_else(|| {
            unparsable(format!(
                "the attribute type `{label}` holds `{name}`, which is not a value type this \
                 crate models"
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model of `text`, written for TypeDB to read.
    fn parse_schema(text: &str) -> Parsed<SchemaModel> {
        super::parse_schema(text, Dialect::Written)
    }

    #[test]
    fn a_value_is_read_as_its_dialect_spells_it_and_held_in_one_spelling() {
        // The value `C:\temp`, a quote, a line break whose next line looks like a comment,
        // and numbers the developer spelled their own way.
        let written = "define attribute path, value string \
            @values(\"C:\\\\temp\", \"q\\\"t\", \"a\\n# b\");\n\
            # a comment\n\
            attribute ratio, value double @range(0.50..1e3);";
        let printed = "define\n\nattribute path,\n value string \
            @values(\"C:\\temp\", \"q\\\"t\", \"a\n# b\");\n\
            attribute ratio,\n value double @range(0.5..1000.0);";
        let model = parse_schema(written).expect("parsed");
        assert_eq!(
            super::parse_schema(printed, Dialect::Printed).expect("parsed"),
            model
        );
        assert_eq!(
            model.attributes["path"].constraints.values.as_deref(),
            Some(
                &[
                    r#""C:\\temp""#.to_owned(),
                    r#""q\"t""#.to_owned(),
                    r#""a\n# b""#.to_owned()
                ][..]
            )
        );
        let range = Some((Some("0.5".to_owned()), Some("1000.0".to_owned())));
        assert_eq!(model.attributes["ratio"].constraints.range, range);
        assert_eq!(
            parse_schema(&model.to_string()).expect("parsed again"),
            model
        );
    }

    /// A schema as TypeDB 3.15 answers it, layout included.
    const FROM_THE_SERVER: &str = r#"define

attribute person-id,
 value string;
attribute email @independent,
 value string @regex("^.+@.+\d*\"?$");
attribute stage,
 value string @values("draft", "live");
attribute age,
 value integer @range(0..150);
attribute base-id @abstract,
 value string;
attribute page-id,
  sub base-id;
entity party @abstract,
  owns person-id @key;
entity person,
  sub party,
  owns age @card(0..1) @range(0..120),
  owns email @unique @card(0..1),
  owns stage @card(1..1),
  plays employment:employee;
relation employment,
  relates employee @card(1..1),
  relates employer @card(0..);
relation parentship @abstract,
  relates child @card(1..1),
  relates parent @abstract @card(0..2);
relation fathership,
  sub parentship,
  relates father as parent @card(0..1);
"#;

    fn unparsable_reason(text: &str) -> String {
        match parse_schema(text) {
            Err(TypeqlMigrationError::Unparsable { reason }) => reason,
            other => panic!("not refused: {other:?}"),
        }
    }

    #[test]
    fn what_the_server_answers_is_read_into_the_model() {
        let model = parse_schema(FROM_THE_SERVER).expect("parsed");
        assert_eq!(model.attributes.len(), 6);
        let email = &model.attributes["email"];
        assert!(email.independent);
        assert_eq!(email.value, Some(ValueType::String));
        assert_eq!(email.constraints.regex.as_deref(), Some(r#"^.+@.+\d*"?$"#));
        let page_id = &model.attributes["page-id"];
        assert_eq!(
            (page_id.sub.as_deref(), page_id.value),
            (Some("base-id"), None)
        );
        let person = &model.objects["person"];
        assert_eq!(person.kind, ObjectKind::Entity);
        assert_eq!(person.sub.as_deref(), Some("party"));
        assert!(person.owns["email"].unique && !person.owns["email"].key);
        assert_eq!(
            person.owns["age"].constraints.range,
            Some((Some("0".to_owned()), Some("120".to_owned())))
        );
        assert!(
            person
                .plays
                .contains(&("employment".to_owned(), "employee".to_owned()))
        );
    }

    #[test]
    fn a_key_and_the_roles_are_read_with_what_they_imply() {
        let model = parse_schema(FROM_THE_SERVER).expect("parsed");
        let key = &model.objects["party"].owns["person-id"];
        assert!(key.key && key.unique);
        assert_eq!(key.cardinality, Cardinality::ONE);
        let father = &model.objects["fathership"].relates["father"];
        assert_eq!(father.specialises.as_deref(), Some("parent"));
        assert!(model.objects["parentship"].relates["parent"].is_abstract);
        assert_eq!(
            model.objects["employment"].relates["employer"].cardinality,
            Cardinality::MANY
        );
    }

    #[test]
    fn a_model_written_out_is_read_back_equal() {
        let model = parse_schema(FROM_THE_SERVER).expect("parsed");
        let written = model.to_string();
        assert!(typeql::parse_query(&written).is_ok(), "{written}");
        assert_eq!(parse_schema(&written).expect("parsed again"), model);
        // The pattern as the regex engine reads it: one backslash, and the quote bare.
        assert_eq!(
            model.attributes["email"].constraints.regex.as_deref(),
            Some(r#"^.+@.+\d*"?$"#)
        );
        let email = r#"  attribute email @independent, value string @regex("^.+@.+\d*\"?$");"#;
        assert!(written.contains(email), "{written}");
        assert!(
            written.contains(
                "  entity person, sub party, owns age @card(0..1) @range(0..120), owns email \
                 @unique @card(0..1), owns stage @card(1..1), plays employment:employee;"
            ),
            "{written}"
        );
    }

    #[test]
    fn empty_text_and_comments_are_the_empty_schema() {
        assert!(parse_schema("").expect("parsed").is_empty());
        assert!(
            parse_schema("# nothing yet\n\n")
                .expect("parsed")
                .is_empty()
        );
        assert_eq!(SchemaModel::default().to_string(), "");
    }

    #[test]
    fn an_ownership_and_a_role_with_no_card_get_the_servers_default() {
        let model = parse_schema(
            "define attribute name, value string; entity person, owns name; \
             relation marriage, relates spouse;",
        )
        .expect("parsed");
        assert_eq!(
            model.objects["person"].owns["name"].cardinality,
            Cardinality::OPTIONAL
        );
        assert_eq!(
            model.objects["marriage"].relates["spouse"].cardinality,
            Cardinality::OPTIONAL
        );
    }

    #[test]
    fn a_function_is_kept_by_its_name_and_written_back() {
        let model = parse_schema(
            "define entity person; fun people() -> { person }: match $p isa person; return { $p };",
        )
        .expect("parsed");
        assert_eq!(model.functions.keys().collect::<Vec<_>>(), ["people"]);
        assert_eq!(
            parse_schema(&model.to_string()).expect("parsed again"),
            model
        );
    }

    #[test]
    fn a_type_declared_in_two_statements_is_one_type() {
        let model = parse_schema(
            "define attribute name, value string; entity person; person owns name @card(1..1);",
        )
        .expect("parsed");
        assert_eq!(
            model.objects["person"].owns["name"].cardinality,
            Cardinality::ONE
        );
    }

    #[test]
    fn text_that_is_not_a_define_is_refused() {
        assert!(unparsable_reason("undefine person;").contains("not a `define`"));
        assert!(!unparsable_reason("define entity;").is_empty());
        let refused = parse_schema("match $p isa person;").expect_err("refused");
        assert_eq!(
            fundamental_core::Error::error_code(&refused),
            "TYPEQL_MIG_003"
        );
    }

    #[test]
    fn what_the_model_does_not_hold_is_refused_by_name() {
        let reason = unparsable_reason("define entity person @cascade;");
        assert!(
            reason.contains("`@cascade` on `person` is not modelled"),
            "{reason}"
        );
        let reason = unparsable_reason("define person owns name;");
        assert!(reason.contains("without saying whether"), "{reason}");
        let reason =
            unparsable_reason("define attribute tags, value string; entity person, owns tags[];");
        assert!(reason.contains("not a plain label"), "{reason}");
    }
}
