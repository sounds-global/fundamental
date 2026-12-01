//! [`ExistingFileRefusal`]: how a command that never overwrites a file refuses one that exists.

use std::path::Path;

use crate::CliError;

/// Which command refuses a file that already exists, so the refusal says what to do instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExistingFileRefusal {
    /// A `fun generate` target file ([`CliError::GeneratedFileExists`], `CLI_085`).
    Generated,
    /// The app's `src/authz.rs` that `fun add authz` writes ([`CliError::AuthzModuleExists`],
    /// `CLI_097`).
    AuthzModule,
    /// A file `fun new` or a `fun add` crate scaffolds ([`CliError::ScaffoldFilesExist`],
    /// `CLI_105`).
    Scaffolded,
}

impl ExistingFileRefusal {
    /// The refusal of the existing file at `path`.
    pub(crate) fn error(self, path: &Path) -> CliError {
        match self {
            Self::Generated => CliError::GeneratedFileExists {
                path: path.display().to_string(),
            },
            Self::AuthzModule => CliError::AuthzModuleExists {
                path: path.display().to_string(),
            },
            Self::Scaffolded => CliError::scaffold_files_exist([path]),
        }
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;

    #[test]
    fn a_generated_file_is_refused_as_cli_085() {
        let err = ExistingFileRefusal::Generated.error(Path::new("src/models/post.rs"));
        assert!(
            matches!(&err, CliError::GeneratedFileExists { path } if path == "src/models/post.rs"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_085");
        assert_eq!(err.http_status_code(), 409);
    }

    #[test]
    fn the_apps_authz_module_is_refused_as_cli_097() {
        let err = ExistingFileRefusal::AuthzModule.error(Path::new("apps/main/src/authz.rs"));
        assert!(
            matches!(&err, CliError::AuthzModuleExists { path } if path == "apps/main/src/authz.rs"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_097");
        assert_eq!(err.http_status_code(), 409);
    }

    #[test]
    fn a_scaffolded_file_is_refused_as_cli_105() {
        let err = ExistingFileRefusal::Scaffolded.error(Path::new("acme/fun.toml"));
        assert!(
            matches!(&err, CliError::ScaffoldFilesExist { files } if *files == [Path::new("acme/fun.toml")]),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_105");
        assert_eq!(err.http_status_code(), 409);
    }
}
