//! [`compile`] — builds one stylesheet with the pinned `tailwindcss`.

use std::env::temp_dir;
use std::path::Path;

use tracing::instrument;

use super::pinned_dir;
use super::scratch_dir::run;
use crate::BuildError;

/// Builds the stylesheet `input` describes into `output` with the pinned `tailwindcss`, its
/// `@source` lines read from `input`'s directory.
///
/// # Errors
/// [`BuildError::Tailwind`] or [`BuildError::TailwindIo`] when the pinned binary cannot be had
/// (see [`pinned_dir`]); [`BuildError::TailwindSpawn`] when it cannot be started;
/// [`BuildError::Tailwind`] when it refuses the input; [`BuildError::TailwindIo`] when its
/// scratch `TMPDIR` cannot be made.
#[instrument(skip_all, fields(input = %input.display()))]
pub fn compile(input: &Path, output: &Path) -> Result<(), BuildError> {
    run(
        &pinned_dir()?.join("tailwindcss"),
        input,
        output,
        &temp_dir(),
    )
}
