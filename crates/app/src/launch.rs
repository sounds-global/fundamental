use std::ffi::OsString;
use std::path::PathBuf;

use fundamental_config::AppSettings;

/// What an app's binary was asked to do by its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Launch {
    /// Serve the app.
    Serve,
    /// `check-config [manifest]`: check the release at `manifest` and start nothing.
    CheckConfig(PathBuf),
    /// `export [folder]`: write the app as a static site into `folder` and serve nothing.
    Export(PathBuf),
}

impl Launch {
    /// The folder `export` writes into when it names none.
    pub(crate) const EXPORT_DIR: &'static str = "out";

    /// What `args`, the arguments after the binary's name, ask for.
    pub(crate) fn from_args(mut args: impl Iterator<Item = OsString>) -> Self {
        match args.next() {
            Some(word) if word == "check-config" => Self::CheckConfig(
                args.next()
                    .map_or_else(|| PathBuf::from(AppSettings::MANIFEST), PathBuf::from),
            ),
            Some(word) if word == "export" => Self::Export(
                args.next()
                    .map_or_else(|| PathBuf::from(Self::EXPORT_DIR), PathBuf::from),
            ),
            _ => Self::Serve,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(args: &[&str]) -> Launch {
        Launch::from_args(args.iter().map(OsString::from))
    }

    #[test]
    fn no_argument_serves() {
        assert_eq!(launch(&[]), Launch::Serve);
    }

    #[test]
    fn check_config_checks_the_manifest_named_or_the_default() {
        assert_eq!(
            launch(&["check-config", "next/fun.toml"]),
            Launch::CheckConfig(PathBuf::from("next/fun.toml"))
        );
        assert_eq!(
            launch(&["check-config"]),
            Launch::CheckConfig(PathBuf::from(AppSettings::MANIFEST))
        );
    }

    #[test]
    fn export_writes_into_the_folder_named_or_the_default() {
        assert_eq!(
            launch(&["export", "site"]),
            Launch::Export(PathBuf::from("site"))
        );
        assert_eq!(launch(&["export"]), Launch::Export(PathBuf::from("out")));
    }
}
