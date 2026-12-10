//! The one seam through which `fun` starts a program: [`run_program()`] waits for its exit status,
//! [`capture_program()`] also captures its output. Each opens a span carrying the program, maps a
//! start failure to [`CliError::CommandSpawn`](crate::CliError::CommandSpawn) and logs a non-zero
//! exit, leaving the caller to map the exit to its own error.

mod capture_program;
#[cfg(test)]
mod missing_program;
mod run_program;
mod spawn_failure_as;

pub(crate) use capture_program::capture_program;
#[cfg(test)]
pub(crate) use missing_program::MISSING_PROGRAM;
pub(crate) use run_program::run_program;
pub(crate) use spawn_failure_as::spawn_failure_as;
