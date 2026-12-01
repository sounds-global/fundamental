//! [`ServedOn`] — whose async runtime an app is served on.

use std::fmt::{self, Display, Formatter};

/// Whose async runtime an app is served on, which decides whether its thread stack size applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ServedOn {
    /// The runtime [`App::run`](crate::App::run) built, its worker threads given the app's
    /// thread stack size.
    RunsOwnRuntime,
    /// A runtime the caller of [`App::serve`](crate::App::serve) owns, whose stack the app
    /// leaves alone.
    CallersRuntime,
}

impl ServedOn {
    /// Whether a thread stack size of `bytes` reached the runtime's worker threads.
    pub(crate) fn applies(self, bytes: Option<usize>) -> bool {
        bytes.is_some() && self == Self::RunsOwnRuntime
    }
}

impl Display for ServedOn {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::RunsOwnRuntime => "the runtime run() built",
            Self::CallersRuntime => "the caller's runtime",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stack_size_applies_on_the_runtime_run_built() {
        assert!(ServedOn::RunsOwnRuntime.applies(Some(8 * 1024 * 1024)));
    }

    #[test]
    fn a_stack_size_is_left_to_the_callers_runtime() {
        assert!(!ServedOn::CallersRuntime.applies(Some(8 * 1024 * 1024)));
    }

    #[test]
    fn without_a_stack_size_nothing_is_applied() {
        assert!(!ServedOn::RunsOwnRuntime.applies(None));
    }

    #[test]
    fn each_runtime_names_itself() {
        assert_eq!(
            ServedOn::RunsOwnRuntime.to_string(),
            "the runtime run() built"
        );
        assert_eq!(ServedOn::CallersRuntime.to_string(), "the caller's runtime");
    }
}
