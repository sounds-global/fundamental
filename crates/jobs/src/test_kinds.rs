//! `kind_problems`, which reads the `kinds` problems out of a refused declaration.

use fundamental_core::Error as _;

use crate::JobError;

/// The `kinds` problems of `error`, as (code, message) pairs, which must be a
/// [`JobError::InvalidKinds`].
pub(crate) fn kind_problems(error: JobError) -> Vec<(String, String)> {
    assert_eq!(error.error_code(), "JOBS_002");
    let JobError::InvalidKinds { problems } = error else {
        panic!("not an InvalidKinds: {error:?}");
    };
    problems
        .errors_for_field("kinds")
        .iter()
        .map(|problem| (problem.code.clone(), problem.message.clone()))
        .collect()
}
