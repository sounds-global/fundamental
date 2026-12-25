//! Compile-fail guards for the attribute macros.

/// An action's typed `path()` refuses a raw id, so no form can carry a UUID to its endpoint.
#[test]
fn an_action_path_refuses_a_raw_id() {
    trybuild::TestCases::new().compile_fail("tests/compile_fail/no_raw_id_in_an_action_path.rs");
}

/// A slice's name, given or taken from its function, is a stored name or the slice does not
/// compile.
#[test]
fn a_slice_refuses_a_name_that_is_not_a_stored_name() {
    trybuild::TestCases::new()
        .compile_fail("tests/compile_fail/no_slice_under_a_name_that_is_not_stored.rs");
}

/// A projection's name, given or taken from its function, is a stored name or the projection
/// does not compile.
#[test]
fn a_projection_refuses_a_name_that_is_not_a_stored_name() {
    trybuild::TestCases::new()
        .compile_fail("tests/compile_fail/no_projection_under_a_name_that_is_not_stored.rs");
}

/// What TypeDB cannot store is refused where the model is written, not when it is first saved.
#[test]
fn a_typedb_model_refuses_what_typedb_cannot_store() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/compile_fail/no_entity_without_an_id.rs");
    cases.compile_fail("tests/compile_fail/no_entity_with_two_ids.rs");
    cases.compile_fail("tests/compile_fail/no_list_in_an_entity.rs");
    cases.compile_fail("tests/compile_fail/no_optional_entity_id.rs");
    cases.compile_fail("tests/compile_fail/no_entity_field_typedb_cannot_hold.rs");
    cases.compile_fail("tests/compile_fail/no_unique_double_in_an_entity.rs");
    cases.compile_fail("tests/compile_fail/no_regex_on_a_number.rs");
    cases.compile_fail("tests/compile_fail/no_regex_typedb_would_read_otherwise.rs");
    cases.compile_fail("tests/compile_fail/no_listed_value_typedb_cannot_print_back.rs");
    cases.compile_fail("tests/compile_fail/no_constraint_value_typedb_does_not_take.rs");
    cases.compile_fail("tests/compile_fail/no_reserved_word_as_a_label.rs");
    cases.compile_fail("tests/compile_fail/no_own_name_for_a_shared_attribute.rs");
}

/// A relation's roles and the entities that play them are checked against each other where they
/// are written: a role with no player, of another id type or that its player does not declare,
/// and a `plays` of a role that is not there or not the entity's.
#[test]
fn a_typedb_relation_refuses_roles_and_players_that_do_not_agree() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/compile_fail/no_relation_without_a_role.rs");
    cases.compile_fail("tests/compile_fail/no_role_without_a_player.rs");
    cases.compile_fail("tests/compile_fail/no_role_with_two_player_types.rs");
    cases.compile_fail("tests/compile_fail/no_role_holding_another_id.rs");
    cases.compile_fail("tests/compile_fail/no_list_of_players_in_a_role.rs");
    cases.compile_fail("tests/compile_fail/no_plays_of_a_role_that_does_not_exist.rs");
    cases.compile_fail("tests/compile_fail/no_plays_of_a_role_another_entity_plays.rs");
    cases.compile_fail("tests/compile_fail/no_role_its_player_does_not_declare.rs");
}

/// A hierarchy TypeDB would refuse, or that the models could not be read back from, is refused
/// where it is written: two supertypes, a subtype with an id of its own or a field it inherits,
/// an abstract subtype of a concrete type, a variant that is no subtype, a role that specialises
/// none or more than the one it names or that has no supertype to specialise one of, and an
/// abstract attribute type as a field or as the subtype of a concrete one.
#[test]
fn a_typedb_subtype_refuses_a_hierarchy_that_does_not_hold() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/compile_fail/no_entity_with_two_supertypes.rs");
    cases.compile_fail("tests/compile_fail/no_subtype_with_its_own_id.rs");
    cases.compile_fail("tests/compile_fail/no_field_a_supertype_owns_already.rs");
    cases.compile_fail("tests/compile_fail/no_abstract_subtype_of_a_concrete_entity.rs");
    cases.compile_fail("tests/compile_fail/no_variant_that_is_no_subtype.rs");
    cases.compile_fail("tests/compile_fail/no_specialising_a_role_that_does_not_exist.rs");
    cases.compile_fail("tests/compile_fail/no_role_wider_than_the_one_it_specialises.rs");
    cases.compile_fail("tests/compile_fail/no_specialising_role_without_a_supertype.rs");
    cases.compile_fail("tests/compile_fail/no_attribute_subtype_of_another_value_type.rs");
    cases.compile_fail("tests/compile_fail/no_field_of_an_abstract_attribute_type.rs");
}

/// A typed query is checked against its model where it is written: a field the model does not
/// have, a value of another type, an order on a type with none, and a role the entity does not
/// play do not compile.
#[test]
fn a_typed_query_refuses_what_its_model_does_not_hold() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/compile_fail/no_query_on_a_field_the_model_does_not_have.rs");
    cases.compile_fail("tests/compile_fail/no_query_comparing_a_field_with_another_type.rs");
    cases.compile_fail("tests/compile_fail/no_query_ordering_a_type_that_has_no_order.rs");
    cases.compile_fail("tests/compile_fail/no_query_through_a_role_the_entity_does_not_play.rs");
    cases.compile_fail("tests/compile_fail/no_two_traversals_under_one_name.rs");
}

/// A relation is addressed as the model says it can be: by a key or by its players, whichever
/// identifies it, and by the roles it relates with the ids their fields hold.
#[test]
fn a_typedb_relation_is_addressed_by_the_identity_and_the_roles_it_has() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/compile_fail/no_key_of_a_relation_identified_by_its_players.rs");
    cases.compile_fail("tests/compile_fail/no_role_the_relation_does_not_relate.rs");
}

/// What a model declares beside its type is checked where it is written, and an attribute
/// newtype behaves in a query as the value it wraps.
#[test]
fn a_typedb_model_refuses_declarations_that_do_not_hold() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/compile_fail/no_domain_beside_a_connection.rs");
    cases.compile_fail("tests/compile_fail/no_order_on_a_newtype_whose_value_has_none.rs");
}

/// Hand-written TypeQL is checked where it is written: text TypeDB's grammar refuses, a schema
/// query, a comparison of two constants, a path no model declares, an encrypted field named as
/// a label, a value TypeDB cannot hold, and a row that reads a variable its query does not
/// select do not compile.
#[test]
fn a_written_query_refuses_what_typedb_and_its_models_do_not_hold() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/compile_fail/no_written_query_that_is_not_typeql.rs");
    cases.compile_fail("tests/compile_fail/no_schema_query_written_by_hand.rs");
    cases.compile_fail("tests/compile_fail/no_written_query_comparing_two_constants.rs");
    cases.compile_fail("tests/compile_fail/no_written_query_naming_what_no_model_declares.rs");
    cases.compile_fail("tests/compile_fail/no_written_query_naming_an_encrypted_field.rs");
    cases.compile_fail("tests/compile_fail/no_written_query_binding_what_typedb_cannot_hold.rs");
    cases.compile_fail("tests/compile_fail/no_row_reading_a_variable_the_query_does_not_select.rs");
}

/// A TypeDB function is checked where it is declared: an argument or a returned type TypeQL
/// cannot name, a `return` that is not what the signature says, and a value bound in its body
/// do not compile.
#[test]
fn a_typedb_function_refuses_a_signature_its_body_and_typeql_do_not_hold() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/compile_fail/no_function_over_a_type_typeql_cannot_name.rs");
    cases.compile_fail("tests/compile_fail/no_function_whose_return_is_not_its_signature.rs");
}

/// `soft_delete` declares one marker for a type and its subtypes: a field stored under the
/// marker's label, and a subtype that declares the marker again, do not compile.
#[test]
fn a_soft_deletable_typedb_model_declares_its_marker_once() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/compile_fail/no_field_under_the_soft_delete_marker.rs");
    cases
        .compile_fail("tests/compile_fail/no_soft_delete_on_a_subtype_of_a_soft_deletable_type.rs");
}

/// What a hand-written query asks of a soft delete is checked where it is written: the alive
/// of a model nothing hides, the deleted of a model with no marker, a variable or an argument
/// named as the one the form names itself, and a form that is not a model and one variable, do
/// not compile.
#[test]
fn a_written_query_asks_only_what_a_soft_delete_holds() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail(
        "tests/compile_fail/no_written_query_asking_for_the_alive_of_what_is_never_deleted.rs",
    );
    cases.compile_fail("tests/compile_fail/no_written_query_naming_the_variable_alive_names.rs");
}

/// An encrypted field is a secret, stored as ciphertext TypeDB cannot read: `encrypted` on a
/// plain field, a key, uniqueness, a constraint or a set on a secret, a secret on a relation
/// with no key, a rename of what the ciphertext is bound to, and a query that reads the value,
/// do not compile.
#[test]
fn an_encrypted_typedb_field_is_one_secret_that_nothing_reads() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/compile_fail/no_encrypted_on_a_field_that_is_no_secret.rs");
    cases.compile_fail("tests/compile_fail/no_encrypted_field_that_typedb_would_read.rs");
    cases.compile_fail("tests/compile_fail/no_encrypted_field_on_a_relation_without_a_key.rs");
    cases.compile_fail("tests/compile_fail/no_rename_of_what_a_ciphertext_is_bound_to.rs");
    cases.compile_fail("tests/compile_fail/no_query_on_the_value_of_an_encrypted_field.rs");
}

/// A field in transition goes one way between a `String` and a `SecretString`, and holds
/// ciphertext for part of it: `sealing` on another type than `SecretString`, `unsealing` on
/// another than `String` or beside `encrypted`, both at once, and what an encrypted field
/// refuses, do not compile.
#[test]
fn a_typedb_field_in_transition_goes_one_way_between_text_and_its_ciphertext() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/compile_fail/no_field_in_transition_that_is_misdeclared.rs");
}

/// A mount list is checked against stored names while the crate compiles: a job it both mounts
/// and retires fails the build, naming the job.
#[test]
fn a_mount_list_refuses_a_name_it_both_mounts_and_retires() {
    trybuild::TestCases::new()
        .compile_fail("tests/compile_fail/no_job_that_is_both_mounted_and_retired.rs");
}
