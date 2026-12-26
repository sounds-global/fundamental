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
    /// `export [folder] [--base <path>]`: write the app as a static site into `folder`, to be
    /// served under `path`, and serve nothing.
    Export {
        /// The folder the site is written into.
        out: PathBuf,
        /// The path the site is served under, when it is not the root of its host.
        base: Option<String>,
    },
}

impl Launch {
    /// The folder `export` writes into when it names none.
    pub(crate) const EXPORT_DIR: &'static str = "out";

    /// The option of `export` that names the path the site is served under.
    const BASE: &'static str = "--base";

    /// What `args`, the arguments after the binary's name, ask for.
    pub(crate) fn from_args(mut args: impl Iterator<Item = OsString>) -> Self {
        match args.next() {
            Some(word) if word == "check-config" => Self::CheckConfig(
                args.next()
                    .map_or_else(|| PathBuf::from(AppSettings::MANIFEST), PathBuf::from),
            ),
            Some(word) if word == "export" => Self::export(args),
            _ => Self::Serve,
        }
    }

    /// What the arguments after `export` ask for: a folder and `--base <path>`, in either order.
    fn export(mut args: impl Iterator<Item = OsString>) -> Self {
        let (mut out, mut base) = (None, None);
        while let Some(word) = args.next() {
            if word == Self::BASE {
                base = args.next().map(|path| path.to_string_lossy().into_owned());
            } else if out.is_none() {
                out = Some(PathBuf::from(word));
            }
        }
        Self::Export {
            out: out.unwrap_or_else(|| PathBuf::from(Self::EXPORT_DIR)),
            base,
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
            Launch::Export {
                out: PathBuf::from("site"),
                base: None
            }
        );
        assert_eq!(
            launch(&["export"]),
            Launch::Export {
                out: PathBuf::from("out"),
                base: None
            }
        );
    }

    #[test]
    fn export_takes_the_path_the_site_is_served_under() {
        let served_under_docs = Launch::Export {
            out: PathBuf::from("site"),
            base: Some("/docs".to_owned()),
        };
        assert_eq!(
            launch(&["export", "site", "--base", "/docs"]),
            served_under_docs
        );
        assert_eq!(
            launch(&["export", "--base", "/docs", "site"]),
            served_under_docs
        );
    }
}
