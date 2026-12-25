//! What the TypeDB schema types write is TypeQL the pinned grammar accepts.

use fundamental_core::model::typeql::{
    AttributeType, Cardinality, EntityType, Owns, Plays, RelationType, Role, ValueConstraint,
    ValueType,
};

/// Parses `statements` as the body of one `define` query.
fn parsed(statements: &[String]) {
    let query = format!("define\n{}", statements.join("\n"));
    if let Err(refusal) = typeql::parse_query(&query) {
        panic!("TypeQL refused:\n{query}\n{refusal}");
    }
}

const ID: Owns = Owns {
    attribute: "person-id",
    cardinality: Cardinality::ONE,
    key: true,
    unique: true,
    constraints: &[],
};

const AGE: Owns = Owns {
    attribute: "person-age",
    cardinality: Cardinality::OPTIONAL,
    key: false,
    unique: false,
    constraints: &[ValueConstraint::Range {
        from: Some("0"),
        to: Some("150"),
    }],
};

const EMAIL: Owns = Owns {
    attribute: "email",
    cardinality: Cardinality::ONE,
    key: false,
    unique: true,
    constraints: &[],
};

const TAGS: Owns = Owns {
    attribute: "person-tag",
    cardinality: Cardinality::MANY,
    key: false,
    unique: false,
    constraints: &[],
};

/// A name `check_label` refuses for its characters does not parse as a label either.
#[test]
fn a_misspelt_label_is_refused_by_the_grammar_too() {
    use fundamental_core::model::typeql::check_label;

    for label in ["person.name", "person:name", "0day", "has space"] {
        assert!(check_label(label).is_err(), "{label}");
        let query = format!("define\nattribute {label}, value string;");
        assert!(typeql::parse_query(&query).is_err(), "{query}");
    }
}

/// `check_label` is the stricter of the two on reserved words: the grammar takes one where a
/// `define` declares a type, and it would then be unusable in a query that names it.
#[test]
fn a_reserved_word_is_refused_though_a_define_would_take_it() {
    use fundamental_core::model::typeql::{LabelRefusal, check_label};

    assert_eq!(check_label("match"), Err(LabelRefusal::Reserved));
    assert!(typeql::parse_query("define\nattribute match, value string;").is_ok());
}

#[test]
fn every_value_type_declares_an_attribute() {
    let attributes: Vec<String> = [
        ValueType::Boolean,
        ValueType::Integer,
        ValueType::Double,
        ValueType::Decimal,
        ValueType::String,
        ValueType::Date,
        ValueType::Datetime,
        ValueType::DatetimeTz,
        ValueType::Duration,
    ]
    .into_iter()
    .enumerate()
    .map(|(index, value)| {
        let label: &'static str = Box::leak(format!("thing-{index}").into_boxed_str());
        AttributeType {
            sub: None,
            is_abstract: false,
            label,
            value,
            constraints: &[],
            independent: false,
        }
        .to_string()
    })
    .collect();
    parsed(&attributes);
}

#[test]
fn a_constrained_and_independent_attribute_is_declared() {
    parsed(&[
        AttributeType {
            sub: None,
            is_abstract: false,
            label: "email",
            value: ValueType::String,
            constraints: &[ValueConstraint::Regex(r#"^[^@"\s]+@.+\.\w+$"#)],
            independent: true,
        }
        .to_string(),
        AttributeType {
            sub: None,
            is_abstract: false,
            label: "status",
            value: ValueType::String,
            constraints: &[ValueConstraint::Values(&[r#""draft""#, r#""live""#])],
            independent: false,
        }
        .to_string(),
        AttributeType {
            sub: None,
            is_abstract: false,
            label: "score",
            value: ValueType::Integer,
            constraints: &[ValueConstraint::Range {
                from: Some("0"),
                to: None,
            }],
            independent: false,
        }
        .to_string(),
    ]);
}

#[test]
fn an_entity_with_every_kind_of_ownership_is_declared() {
    parsed(&[EntityType {
        label: "person",
        sub: None,
        is_abstract: false,
        owns: &[ID, AGE, EMAIL, TAGS],
        plays: &[Plays {
            relation: "employment",
            role: "employee",
        }],
    }
    .to_string()]);
}

#[test]
fn an_abstract_parent_and_its_subtype_are_declared() {
    parsed(&[
        EntityType {
            label: "content",
            sub: None,
            is_abstract: true,
            owns: &[ID],
            plays: &[],
        }
        .to_string(),
        EntityType {
            label: "page",
            sub: Some("content"),
            is_abstract: false,
            owns: &[TAGS],
            plays: &[],
        }
        .to_string(),
        EntityType {
            label: "draft",
            sub: Some("page"),
            is_abstract: true,
            owns: &[],
            plays: &[],
        }
        .to_string(),
    ]);
}

#[test]
fn a_relation_with_roles_ownerships_and_a_role_of_its_own_is_declared() {
    parsed(&[RelationType {
        label: "employment",
        sub: None,
        is_abstract: false,
        relates: &[
            Role {
                specialises: None,
                is_abstract: false,
                name: "employee",
                cardinality: Cardinality::ONE,
            },
            Role {
                specialises: None,
                is_abstract: false,
                name: "employer",
                cardinality: Cardinality::MANY,
            },
        ],
        owns: &[AGE],
        plays: &[Plays {
            relation: "audit",
            role: "subject",
        }],
    }
    .to_string()]);
}

#[test]
fn an_attribute_subtype_and_a_specialised_role_are_declared() {
    let id = AttributeType {
        label: "id",
        sub: None,
        is_abstract: true,
        value: ValueType::String,
        constraints: &[],
        independent: false,
    };
    let page_id = AttributeType {
        label: "page-id",
        sub: Some("id"),
        is_abstract: false,
        ..id
    };
    let interaction = RelationType {
        label: "interaction",
        sub: None,
        is_abstract: true,
        relates: &[Role {
            name: "subject",
            specialises: None,
            is_abstract: true,
            cardinality: Cardinality::ONE,
        }],
        owns: &[],
        plays: &[],
    };
    let viewing = RelationType {
        label: "viewing",
        sub: Some("interaction"),
        is_abstract: false,
        relates: &[Role {
            name: "viewer",
            specialises: Some("subject"),
            is_abstract: false,
            cardinality: Cardinality::ONE,
        }],
        owns: &[],
        plays: &[],
    };
    parsed(&[
        id.to_string(),
        page_id.to_string(),
        interaction.to_string(),
        viewing.to_string(),
    ]);
}
