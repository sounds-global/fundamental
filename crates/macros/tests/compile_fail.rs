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
    cases.compile_fail("tests/compile_fail/no_reserved_word_as_a_label.rs");
    cases.compile_fail("tests/compile_fail/no_own_name_for_a_shared_attribute.rs");
}

/// A mount list is checked against stored names while the crate compiles: a job it both mounts
/// and retires fails the build, naming the job.
#[test]
fn a_mount_list_refuses_a_name_it_both_mounts_and_retires() {
    trybuild::TestCases::new()
        .compile_fail("tests/compile_fail/no_job_that_is_both_mounted_and_retired.rs");
}
