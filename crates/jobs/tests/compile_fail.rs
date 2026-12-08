//! Compile-time guards on `#[job]`: a function of the wrong shape, or a name that cannot be
//! stored, is refused where it is declared, with what a job function looks like.

#[test]
fn a_job_function_of_the_wrong_shape_does_not_compile() {
    trybuild::TestCases::new().compile_fail("tests/compile_fail/*.rs");
}
