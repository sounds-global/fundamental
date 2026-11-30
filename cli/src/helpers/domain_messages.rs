//! [`DomainMessages`]: the parts that give a domain crate its own localized messages.

use std::fs;
use std::path::{Path, PathBuf};

use tracing::{debug, instrument};

use crate::CliError;
use crate::helpers::{MessagesPart, ModuleSource, ensure_module_decl, write_file};

/// The parts of a domain crate that hold and build its MessageFormat 2 messages, and the one
/// place each is spelled, so `fun new`, `fun add domain` and `fun generate message` write them
/// alike: the messages directory `locales/` with the source language's file, the `build.rs`
/// that builds it, and the `messages!()` line in the crate root that declares the typed
/// messages module `m`.
///
/// The directory is the framework's `locales/`, the one `fundamental_messages_build` builds and
/// `fun messages check` checks.
#[derive(Debug)]
pub(crate) struct DomainMessages;

impl DomainMessages {
    /// The source language, which every other language is checked against.
    pub(crate) const SOURCE_LANGUAGE: &str = "en";

    /// The source-language file `fun` writes and adds messages to, under `locales/en/`.
    pub(crate) const SOURCE_FILE: &str = "messages.mf2";

    /// The source-language file a new domain starts with: no message yet.
    pub(crate) const STARTING_SOURCE: &str = "@locale en\n---\n";

    /// The crate root's line that declares the typed messages module `m`.
    pub(crate) const ROOT_LINE: &str = "fundamental::messages::messages!();";

    /// The call a build script that builds the crate's messages makes.
    const BUILD_CALL: &str = "fundamental_messages_build::generate()";

    /// The `build.rs` a domain crate with messages starts with.
    pub(crate) const BUILD_SCRIPT: &str = "//! Builds `locales/` into the typed messages module `m` that `messages!()` declares.\n\n\
         fn main() {\n\
         \x20   fundamental_messages_build::generate();\n\
         }\n";

    /// The source language's directory of the crate at `dir`: `locales/en/`.
    pub(crate) fn source_dir(dir: &Path) -> PathBuf {
        dir.join("locales").join(Self::SOURCE_LANGUAGE)
    }

    /// The source-language file of the crate at `dir`: `locales/en/messages.mf2`.
    pub(crate) fn source_file(dir: &Path) -> PathBuf {
        Self::source_dir(dir).join(Self::SOURCE_FILE)
    }

    /// The crate root's lines that declare the messages module, each ending in a newline.
    pub(crate) fn root_lines() -> String {
        format!("{}\n", Self::ROOT_LINE)
    }

    /// The files a new crate at `dir`, whose root is written with [`Self::root_lines`], holds its
    /// messages in, each with its contents: the source language's file under `locales/` and the
    /// `build.rs` that builds it, as [`Self::add`] writes them.
    pub(crate) fn new_files(dir: &Path) -> impl Iterator<Item = (PathBuf, &'static str)> {
        [MessagesPart::Directory, MessagesPart::BuildScript]
            .into_iter()
            .filter_map(|part| Self::file(part, dir))
    }

    /// What the crate at `dir`, whose root is `root`, lacks to hold its messages, in the order
    /// [`Self::add`] adds them. The root declares the messages module when it holds
    /// [`Self::ROOT_LINE`] as a whole line, as [`ModuleSource::has_line`] decides. Nothing is
    /// written.
    ///
    /// # Errors
    /// [`CliError::BuildScriptTaken`] when the crate has a `build.rs` that does not build its
    /// messages; [`CliError::FileIo`] when it has one that cannot be read.
    #[instrument(skip(root), fields(dir = %dir.display()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    pub(crate) fn lacking(
        dir: &Path,
        root: &ModuleSource<'_>,
    ) -> Result<Vec<MessagesPart>, CliError> {
        let has_directory = Self::source_dir(dir).is_dir();
        let build_script = dir.join("build.rs");
        let has_build_script = build_script.is_file();
        if has_build_script {
            let script = fs::read_to_string(&build_script)
                .map_err(|e| CliError::file_io(&build_script, e))?;
            if !script.contains(Self::BUILD_CALL) {
                return Err(CliError::BuildScriptTaken {
                    path: build_script.display().to_string(),
                });
            }
        }
        let declared = root.has_line(Self::ROOT_LINE);
        debug!(
            has_directory,
            has_build_script, declared, "checked the messages parts of the domain crate"
        );
        let mut lacking = Vec::new();
        if !has_directory {
            lacking.push(MessagesPart::Directory);
        }
        if !has_build_script {
            lacking.push(MessagesPart::BuildScript);
        }
        if !declared {
            lacking.push(MessagesPart::Module);
        }
        Ok(lacking)
    }

    /// Writes `part`, one of what [`Self::lacking`] finds missing, into the crate at `dir`.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when a file cannot be read or written.
    #[instrument(skip(dir), fields(dir = %dir.display()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    pub(crate) fn add(part: MessagesPart, dir: &Path) -> Result<(), CliError> {
        if let Some((path, contents)) = Self::file(part, dir) {
            return write_file(&path, contents);
        }
        let added = ensure_module_decl(&dir.join("src").join("lib.rs"), None, Self::ROOT_LINE)?;
        debug!(added, "declared the messages module in the crate root");
        Ok(())
    }

    /// The file `part` is in the crate at `dir`, with the contents a new one starts with; none
    /// for [`MessagesPart::Module`], a line in the crate root rather than a file of its own.
    fn file(part: MessagesPart, dir: &Path) -> Option<(PathBuf, &'static str)> {
        match part {
            MessagesPart::Directory => Some((Self::source_file(dir), Self::STARTING_SOURCE)),
            MessagesPart::BuildScript => Some((dir.join("build.rs"), Self::BUILD_SCRIPT)),
            MessagesPart::Module => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;

    fn crate_dir() -> TempDir {
        TempDir::new().expect("a temporary directory")
    }

    /// What the crate at `dir` lacks, its root holding `root`, read as the crate root is.
    fn lacking(dir: &Path, root: &str) -> Result<Vec<MessagesPart>, CliError> {
        let root_path = dir.join("src").join("lib.rs");
        fs::create_dir_all(dir.join("src")).expect("the source directory");
        fs::write(&root_path, root).expect("the crate root");
        DomainMessages::lacking(dir, &ModuleSource::read(&root_path)?)
    }

    #[test]
    fn a_root_holding_the_messages_line_indented_lacks_no_module() {
        let dir = crate_dir();
        let root = format!("//! A domain.\n    {}  \n", DomainMessages::ROOT_LINE);
        assert!(
            !lacking(dir.path(), &root)
                .unwrap()
                .contains(&MessagesPart::Module)
        );
    }

    #[test]
    fn a_root_holding_the_messages_line_only_inside_another_line_lacks_the_module() {
        let dir = crate_dir();
        let root = format!("// {}\n", DomainMessages::ROOT_LINE);
        assert!(
            lacking(dir.path(), &root)
                .unwrap()
                .contains(&MessagesPart::Module)
        );
    }

    #[test]
    fn a_crate_with_nothing_lacks_every_part_in_order() {
        let dir = crate_dir();
        assert_eq!(
            lacking(dir.path(), "").unwrap(),
            [
                MessagesPart::Directory,
                MessagesPart::BuildScript,
                MessagesPart::Module,
            ]
        );
    }

    #[test]
    fn a_new_crate_written_with_every_part_lacks_none() {
        let dir = crate_dir();
        for (path, contents) in DomainMessages::new_files(dir.path()) {
            write_file(&path, contents).unwrap();
        }
        let root = DomainMessages::root_lines();
        assert!(lacking(dir.path(), &root).unwrap().is_empty());
    }

    #[test]
    fn a_build_script_that_builds_something_else_is_refused() {
        let dir = crate_dir();
        fs::write(dir.path().join("build.rs"), "fn main() {}\n").unwrap();
        let error = lacking(dir.path(), "").expect_err("a foreign build.rs");
        assert!(
            matches!(&error, CliError::BuildScriptTaken { path } if path.ends_with("build.rs")),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_101");
        assert_eq!(error.http_status_code(), 409);
    }

    /// The crate at a new directory, its root a one-line doc, with every lacking part added.
    fn crate_with_every_part_added() -> TempDir {
        let dir = crate_dir();
        for part in lacking(dir.path(), "//! A domain.\n").unwrap() {
            DomainMessages::add(part, dir.path()).unwrap();
        }
        dir
    }

    fn read(dir: &TempDir, file: &str) -> String {
        fs::read_to_string(dir.path().join(file)).unwrap()
    }

    #[test]
    fn the_messages_directory_added_holds_the_starting_source() {
        let dir = crate_with_every_part_added();
        assert_eq!(read(&dir, "locales/en/messages.mf2"), "@locale en\n---\n");
    }

    #[test]
    fn the_build_script_added_builds_the_messages() {
        let dir = crate_with_every_part_added();
        assert_eq!(read(&dir, "build.rs"), DomainMessages::BUILD_SCRIPT);
    }

    #[test]
    fn the_messages_module_added_is_declared_in_the_crate_root() {
        let dir = crate_with_every_part_added();
        assert_eq!(
            read(&dir, "src/lib.rs"),
            "//! A domain.\nfundamental::messages::messages!();\n"
        );
    }

    #[test]
    fn the_starting_source_declares_no_message() {
        assert_eq!(
            fundamental_messages_build::signatures(DomainMessages::STARTING_SOURCE).unwrap(),
            []
        );
    }
}
