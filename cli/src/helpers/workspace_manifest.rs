//! The [`WorkspaceManifest`]: a format-preserving editor for the workspace root's `Cargo.toml`.

use std::fs;
use std::path::{Path, PathBuf};

use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, Value, table, value};
use tracing::{debug, instrument, warn};

use crate::CliError;
use crate::helpers::{FUNDAMENTAL_GIT, not_a_table};
use crate::ui::Ui;

/// The file name of the manifest at the workspace root.
const FILE: &str = "Cargo.toml";

/// The crate whose `[patch.crates-io]` entry lets sqlx and rusqlite resolve together.
const SQLX_SQLITE: &str = "sqlx-sqlite";

/// A loaded, editable workspace root `Cargo.toml`, keeping comments, order and whitespace.
///
/// It holds only the workspace's own edits and queries (its members and its
/// `[workspace.dependencies]`); a member crate's manifest is a
/// [`CrateManifest`](crate::helpers::CrateManifest).
#[derive(Debug)]
pub(crate) struct WorkspaceManifest {
    path: PathBuf,
    doc: DocumentMut,
}

impl WorkspaceManifest {
    /// The path of the workspace root manifest under `root`, whether or not it exists.
    pub(crate) fn path_in(root: &Path) -> PathBuf {
        root.join(FILE)
    }

    /// Load and parse the `Cargo.toml` of the workspace rooted at `root`.
    ///
    /// # Errors
    /// [`CliError::FileIo`] if it cannot be read, [`CliError::TomlSyntax`] if it is not valid TOML.
    #[instrument(skip_all, fields(path = %Self::path_in(root).display()))]
    pub(crate) fn load(root: &Path) -> Result<Self, CliError> {
        Self::read(root)
    }

    /// Whether the `Cargo.toml` of the workspace rooted at `root` declares `[profile.<profile>]`.
    ///
    /// A root manifest that cannot be read or parsed declares no profile; that is logged as a
    /// warning naming the manifest and the error, and the caller refuses on the missing profile.
    #[instrument(skip_all, fields(path = %Self::path_in(root).display(), profile = profile))]
    pub(crate) fn declares_profile(root: &Path, profile: &str) -> bool {
        Self::read(root)
            .inspect_err(|error| {
                warn!(
                    ?error,
                    "workspace manifest unreadable; it declares no profile"
                );
            })
            .is_ok_and(|manifest| {
                manifest
                    .doc
                    .get("profile")
                    .and_then(|profiles| profiles.get(profile))
                    .is_some()
            })
    }

    /// Whether `[workspace.dependencies]` declares `name`.
    pub(crate) fn declares_workspace_dependency(&self, name: &str) -> bool {
        self.doc
            .get("workspace")
            .and_then(|workspace| workspace.get("dependencies"))
            .and_then(|dependencies| dependencies.get(name))
            .is_some()
    }

    /// Declares `package` under `[workspace.dependencies]` by its path `dir`, right after the
    /// last domain crate the table declares (a `domain_*` entry), or at its end when it declares
    /// none.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when `workspace` or its `dependencies` entry is not a table.
    #[instrument(skip(self), fields(path = %self.path.display()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    pub(crate) fn declare_workspace_path_dependency(
        &mut self,
        package: &str,
        dir: &str,
    ) -> Result<(), CliError> {
        let path = self.path.clone();
        let dependencies = self
            .doc
            .entry("workspace")
            .or_insert_with(table)
            .as_table_mut()
            .ok_or_else(|| not_a_table("workspace", &path))?
            .entry("dependencies")
            .or_insert_with(table)
            .as_table_mut()
            .ok_or_else(|| not_a_table("workspace.dependencies", &path))?;
        let order: Vec<String> = dependencies.iter().map(|(key, _)| key.to_owned()).collect();
        let after = order.iter().rposition(|key| key.starts_with("domain_"));
        let mut inline = InlineTable::new();
        inline.insert("path", Value::from(dir));
        dependencies.insert(package, value(Value::InlineTable(inline)));
        if let Some(after) = after {
            // Twice each held position, so the new entry's odd rank sorts right after `after`.
            let rank = |key: &str| {
                order
                    .iter()
                    .position(|held| held == key)
                    .map_or(after * 2 + 1, |at| at * 2)
            };
            dependencies.sort_values_by(|a, _, b, _| rank(a.get()).cmp(&rank(b.get())));
        }
        debug!(
            package,
            dir,
            after_a_domain = after.is_some(),
            "declared a workspace dependency"
        );
        Ok(())
    }

    /// Lists each of `members` in the `Cargo.toml` of the workspace rooted at `root` and makes
    /// the `sqlx-sqlite` patch as `sqlx_sqlite` says, reading it once and writing it once, and
    /// only when an edit changed it, so a failed edit leaves it as it was. A patch it added is
    /// reported on `ui` once the manifest is saved. See [`Self::ensure_workspace_member`] for how
    /// each member is listed, and [`Self::ensure_sqlx_sqlite_patch`] for the patch.
    ///
    /// # Errors
    /// [`CliError::FileIo`] if it cannot be read or written, [`CliError::TomlSyntax`] if it is not
    /// valid TOML, or [`CliError::TomlParse`] when `workspace` is not a table, its `members` is
    /// not an array, or the patch's `patch` or `patch.crates-io` is not a table.
    #[instrument(
        skip_all,
        fields(
            path = %Self::path_in(root).display(),
            members = members.len(),
            sqlx_sqlite = ?sqlx_sqlite,
        )
    )]
    pub(crate) fn list_workspace_members(
        root: &Path,
        members: &[impl AsRef<str>],
        sqlx_sqlite: SqlxSqlitePatch,
        ui: &Ui,
    ) -> Result<(), CliError> {
        let mut workspace = Self::load(root)?;
        let mut listed = false;
        for member in members {
            listed |= workspace.ensure_workspace_member(member.as_ref())?;
        }
        let patched = workspace.make_sqlx_sqlite_patch(sqlx_sqlite)?;
        if listed || patched {
            workspace.save()?;
        }
        if patched {
            Self::report_sqlx_sqlite_patch_added(ui);
        }
        Ok(())
    }

    /// Lists `member` in `[workspace] members`, keeping the layout; the table and the array are
    /// created when absent. A member an entry already covers, by its path or as cargo reads a
    /// glob, segment by segment with `*` and `?`, is not listed again, which is logged. Returns
    /// whether it was listed.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when `workspace` is not a table or its `members` is not an array.
    #[instrument(skip(self), fields(path = %self.path.display()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    pub(crate) fn ensure_workspace_member(&mut self, member: &str) -> Result<bool, CliError> {
        let path = self.path.clone();
        let members = self
            .doc
            .entry("workspace")
            .or_insert_with(table)
            .as_table_mut()
            .ok_or_else(|| not_a_table("workspace", &path))?
            .entry("members")
            .or_insert_with(|| Item::Value(Value::Array(Array::new())))
            .as_array_mut()
            .ok_or_else(|| CliError::TomlParse {
                path: path.display().to_string(),
                reason: "`workspace.members` is not an array".to_owned(),
            })?;
        if let Some(entry) = members
            .iter()
            .filter_map(Value::as_str)
            .find(|entry| covers(entry, member))
        {
            debug!(member, entry, "workspace member already covered; no change");
            return Ok(false);
        }
        members.push(member);
        debug!(member, "listed a workspace member");
        Ok(true)
    }

    /// Makes the `sqlx-sqlite` patch as `sqlx_sqlite` says: [`Self::ensure_sqlx_sqlite_patch`]
    /// for [`SqlxSqlitePatch::Ensure`], nothing for [`SqlxSqlitePatch::Leave`]. Returns whether
    /// the line was added.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when `patch` or `patch.crates-io` is not a table.
    pub(crate) fn make_sqlx_sqlite_patch(
        &mut self,
        sqlx_sqlite: SqlxSqlitePatch,
    ) -> Result<bool, CliError> {
        match sqlx_sqlite {
            SqlxSqlitePatch::Ensure => self.ensure_sqlx_sqlite_patch(),
            SqlxSqlitePatch::Leave => Ok(false),
        }
    }

    /// Tells the developer the `sqlx-sqlite` patch was added to the root manifest; called once
    /// the manifest holding it is saved, by a command that made the edit within its own.
    pub(crate) fn report_sqlx_sqlite_patch_added(ui: &Ui) {
        ui.status(format!("added the `{SQLX_SQLITE}` patch to {FILE}"));
    }

    /// Adds `sqlx-sqlite = { git = "<the framework's repository>" }` to `[patch.crates-io]`,
    /// creating the table when absent and extending it when present. A `sqlx-sqlite` entry
    /// already there, by git or by path, is left as it is, which is logged. Returns whether the
    /// line was added.
    ///
    /// sqlx and rusqlite resolve together only through that patch, so every command that brings
    /// sqlx into a project (a SQL database, a server surface, or a domain feature that pulls it)
    /// makes this edit within its own edit of the manifest, the one edit that writes the
    /// `sqlx-sqlite` line. It goes through the parsed manifest, never as text: a second
    /// `[patch.crates-io]` header would make the file invalid TOML.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when `patch` or `patch.crates-io` is not a table.
    #[instrument(skip(self), fields(path = %self.path.display()))]
    pub(crate) fn ensure_sqlx_sqlite_patch(&mut self) -> Result<bool, CliError> {
        let crates_io = self.crates_io_patches()?;
        let added = !crates_io.contains_key(SQLX_SQLITE);
        if added {
            let mut git = InlineTable::new();
            git.insert("git", Value::from(FUNDAMENTAL_GIT));
            crates_io.insert(SQLX_SQLITE, value(Value::InlineTable(git)));
        }
        log_sqlx_sqlite_patch(added);
        Ok(added)
    }

    /// The `[patch.crates-io]` table, created after the others when absent, a blank line before
    /// its header and with no `[patch]` header of its own.
    ///
    /// # Errors
    /// [`CliError::TomlParse`] when `patch` or `patch.crates-io` is not a table.
    fn crates_io_patches(&mut self) -> Result<&mut Table, CliError> {
        let path = self.path.clone();
        self.doc
            .entry("patch")
            .or_insert_with(|| {
                let mut patch = Table::new();
                patch.set_implicit(true);
                Item::Table(patch)
            })
            .as_table_mut()
            .ok_or_else(|| not_a_table("patch", &path))?
            .entry("crates-io")
            .or_insert_with(|| {
                let mut crates_io = Table::new();
                crates_io.decor_mut().set_prefix("\n");
                Item::Table(crates_io)
            })
            .as_table_mut()
            .ok_or_else(|| not_a_table("patch.crates-io", &path))
    }

    /// The manifest's text as [`Self::save`] would write it.
    #[cfg(test)]
    pub(crate) fn text(&self) -> String {
        self.doc.to_string()
    }

    /// Write the document back to disk.
    ///
    /// # Errors
    /// [`CliError::FileIo`] if the file cannot be written.
    #[instrument(skip(self), fields(path = %self.path.display()))]
    pub(crate) fn save(&self) -> Result<(), CliError> {
        fs::write(&self.path, self.doc.to_string()).map_err(|e| CliError::file_io(&self.path, e))
    }

    /// Read and parse the root manifest under `root`, with no span of its own: it runs inside
    /// [`Self::load`]'s span, whose error the dispatch in `Cli::run` logs, or
    /// [`Self::declares_profile`]'s, which logs it as a warning.
    fn read(root: &Path) -> Result<Self, CliError> {
        let path = Self::path_in(root);
        let text = fs::read_to_string(&path).map_err(|e| CliError::file_io(&path, e))?;
        let doc = text
            .parse::<DocumentMut>()
            .map_err(|e| CliError::toml_syntax(&path, e))?;
        Ok(Self { path, doc })
    }
}

/// Whether a command's edit of the root manifest makes sure the workspace patches `sqlx-sqlite`:
/// it does for a command that brings sqlx into the project, and leaves `[patch.crates-io]` as it
/// is otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SqlxSqlitePatch {
    /// Add the `sqlx-sqlite` line when the workspace lacks it: the command brings sqlx.
    Ensure,
    /// Leave the patches as they are: the command brings no sqlx.
    Leave,
}

impl SqlxSqlitePatch {
    /// [`Self::Ensure`] for a command that `brings_sqlx`, [`Self::Leave`] otherwise.
    pub(crate) const fn when(brings_sqlx: bool) -> Self {
        if brings_sqlx {
            Self::Ensure
        } else {
            Self::Leave
        }
    }
}

/// Logs whether the `sqlx-sqlite` line was added, or was already there and kept.
///
/// A helper rather than an inline `debug!` so the event's macro expansion stays out of
/// [`WorkspaceManifest::ensure_sqlx_sqlite_patch`]'s `cognitive_complexity` score, as
/// `practices/rust/instrument-sync.md` asks instead of an `#[expect]`.
fn log_sqlx_sqlite_patch(added: bool) {
    debug!(added, "the workspace patches sqlx-sqlite");
}

/// Whether the workspace `members` entry `pattern` names `member`, segment by segment with
/// cargo's `*` and `?`.
fn covers(pattern: &str, member: &str) -> bool {
    let pattern: Vec<&str> = pattern.trim_end_matches('/').split('/').collect();
    let member: Vec<&str> = member.trim_end_matches('/').split('/').collect();
    pattern.len() == member.len()
        && pattern
            .iter()
            .zip(&member)
            .all(|(glob, segment)| segment_matches(glob.as_bytes(), segment.as_bytes()))
}

/// Whether the one path segment `text` matches `glob`, with `*` for any run and `?` for one byte.
fn segment_matches(glob: &[u8], text: &[u8]) -> bool {
    match (glob.first(), text.first()) {
        (None, None) => true,
        (Some(b'*'), _) => {
            segment_matches(&glob[1..], text)
                || (!text.is_empty() && segment_matches(glob, &text[1..]))
        }
        (Some(b'?'), Some(_)) => segment_matches(&glob[1..], &text[1..]),
        (Some(wanted), Some(got)) if wanted == got => segment_matches(&glob[1..], &text[1..]),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;
    use crate::helpers::{assert_file_io, assert_not_a_table, assert_span, logged};

    /// A workspace root holding `body` as its `Cargo.toml`, and the manifest loaded from it.
    fn root_with(body: &str) -> (TempDir, WorkspaceManifest) {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("Cargo.toml"), body).unwrap();
        let m = WorkspaceManifest::load(tmp.path()).unwrap();
        (tmp, m)
    }

    #[test]
    fn the_manifest_is_the_cargo_toml_at_the_root() {
        assert_eq!(
            WorkspaceManifest::path_in(Path::new("shop")),
            Path::new("shop").join("Cargo.toml")
        );
    }

    #[test]
    fn loading_a_root_with_no_manifest_is_a_file_error_naming_it() {
        let tmp = TempDir::new().unwrap();
        let error = WorkspaceManifest::load(tmp.path()).expect_err("no file");
        assert_file_io(&error, &tmp.path().join("Cargo.toml"));
    }

    #[test]
    fn loading_a_manifest_that_is_not_toml_is_a_parse_error() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("Cargo.toml"), "[workspace\n").unwrap();
        let error = WorkspaceManifest::load(tmp.path()).expect_err("not valid TOML");
        assert!(matches!(&error, CliError::TomlSyntax { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_103");
    }

    #[test]
    fn saving_writes_the_edited_manifest_back_to_the_root() {
        let (tmp, mut m) = root_with("[workspace]\nmembers = []\n");
        m.ensure_workspace_member("apps/main").unwrap();
        m.save().unwrap();
        assert_eq!(
            fs::read_to_string(tmp.path().join("Cargo.toml")).unwrap(),
            "[workspace]\nmembers = [\"apps/main\"]\n"
        );
    }

    #[test]
    fn saving_to_a_root_manifest_that_cannot_be_written_is_a_file_error_naming_it() {
        let (tmp, m) = root_with("[workspace]\n");
        let path = tmp.path().join("Cargo.toml");
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let (saved, logs) = logged(|| m.save());
        assert_file_io(&saved.expect_err("the manifest is a directory"), &path);
        assert_span(&logs, "save", &[("path", &path.display().to_string())]);
    }

    #[test]
    fn a_profile_the_root_declares_is_declared() {
        let (tmp, _m) = root_with("[workspace]\n\n[profile.bench-live]\ninherits = \"release\"\n");
        assert!(WorkspaceManifest::declares_profile(
            tmp.path(),
            "bench-live"
        ));
    }

    #[test]
    fn a_profile_the_root_does_not_declare_is_not_declared() {
        let (tmp, _m) = root_with("[workspace]\n\n[profile.release]\ndebug = true\n");
        assert!(!WorkspaceManifest::declares_profile(
            tmp.path(),
            "bench-live"
        ));
    }

    #[test]
    fn a_root_with_no_manifest_declares_no_profile_and_says_so() {
        let tmp = TempDir::new().unwrap();
        let (declared, logs) =
            logged(|| WorkspaceManifest::declares_profile(tmp.path(), "bench-live"));
        assert!(!declared);
        assert!(logs.contains("WARN"), "{logs}");
        assert!(logs.contains("it declares no profile"), "{logs}");
    }

    #[test]
    fn a_root_manifest_that_is_not_toml_declares_no_profile() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("Cargo.toml"), "[profile.bench-live\n").unwrap();
        assert!(!WorkspaceManifest::declares_profile(
            tmp.path(),
            "bench-live"
        ));
    }

    #[test]
    fn a_workspace_dependency_the_root_lists_is_declared() {
        let (_t, m) =
            root_with("[workspace.dependencies]\ndomain_shop = { path = \"domain/shop\" }\n");
        assert!(m.declares_workspace_dependency("domain_shop"));
    }

    #[test]
    fn a_workspace_dependency_the_root_does_not_list_is_not_declared() {
        let (_t, m) =
            root_with("[workspace.dependencies]\ndomain_shop = { path = \"domain/shop\" }\n");
        assert!(!m.declares_workspace_dependency("domain_billing"));
    }

    #[test]
    fn a_manifest_with_no_workspace_table_declares_no_workspace_dependency() {
        let (_t, m) = root_with("[package]\nname = \"x\"\n");
        assert!(!m.declares_workspace_dependency("domain_shop"));
    }

    #[test]
    fn a_workspace_path_dependency_is_declared_after_the_last_domain() {
        let (_t, mut m) = root_with(
            "[workspace.dependencies]\nserde = \"1\"\ndomain_a = { path = \"domain/a\" }\ntauri = \"2\"\n",
        );
        m.declare_workspace_path_dependency("domain_b", "domain/b")
            .unwrap();
        assert!(
            m.text().contains(
                "domain_a = { path = \"domain/a\" }\ndomain_b = { path = \"domain/b\" }\ntauri = \"2\"\n"
            ),
            "{}",
            m.text()
        );
    }

    #[test]
    fn a_workspace_path_dependency_beside_no_domain_is_declared_at_the_end() {
        let (_t, mut m) = root_with("[workspace.dependencies]\nserde = \"1\"\n");
        m.declare_workspace_path_dependency("domain_b", "domain/b")
            .unwrap();
        assert!(
            m.text()
                .ends_with("serde = \"1\"\ndomain_b = { path = \"domain/b\" }\n"),
            "{}",
            m.text()
        );
    }

    #[test]
    fn a_workspace_path_dependency_in_a_root_with_no_workspace_table_creates_it() {
        let (_t, mut m) = root_with("[package]\nname = \"x\"\n");
        m.declare_workspace_path_dependency("domain_b", "domain/b")
            .unwrap();
        let parsed: toml::Table = m.text().parse().expect("valid TOML");
        assert_eq!(
            parsed["workspace"]["dependencies"]["domain_b"]["path"].as_str(),
            Some("domain/b"),
            "{parsed}"
        );
    }

    #[test]
    fn a_workspace_path_dependency_is_refused_when_workspace_is_not_a_table() {
        let (_t, mut m) = root_with("workspace = 1\n");
        let error = m
            .declare_workspace_path_dependency("domain_b", "domain/b")
            .expect_err("not a table");
        assert_not_a_table(&error, "workspace");
    }

    #[test]
    fn a_workspace_path_dependency_is_refused_when_workspace_dependencies_is_not_a_table() {
        let (_t, mut m) = root_with("[workspace]\ndependencies = 1\n");
        let error = m
            .declare_workspace_path_dependency("domain_b", "domain/b")
            .expect_err("not a table");
        assert_not_a_table(&error, "workspace.dependencies");
    }

    #[test]
    fn a_new_workspace_member_is_appended_to_the_members() {
        let (_t, mut m) = root_with("[workspace]\nresolver = \"2\"\nmembers = [\"apps/main\"]\n");
        m.ensure_workspace_member("apps/billing").unwrap();
        assert_eq!(
            m.text(),
            "[workspace]\nresolver = \"2\"\nmembers = [\"apps/main\", \"apps/billing\"]\n"
        );
    }

    #[test]
    fn a_workspace_member_already_listed_is_not_listed_again() {
        let (_t, mut m) = root_with("[workspace]\nmembers = [\"apps/main\"]\n");
        let (listed, logs) = logged(|| m.ensure_workspace_member("apps/main"));
        listed.unwrap();
        assert_eq!(m.text(), "[workspace]\nmembers = [\"apps/main\"]\n");
        assert!(logs.contains("already covered"), "{logs}");
    }

    #[test]
    fn a_workspace_member_a_glob_covers_is_not_listed() {
        let body = "[workspace]\nmembers = [\"domain/*\", \"apps/*\", \"crates/*\"]\n";
        let (_t, mut m) = root_with(body);
        m.ensure_workspace_member("apps/billing").unwrap();
        assert_eq!(m.text(), body);
    }

    #[test]
    fn a_glob_covers_one_segment_not_the_tree_below_it() {
        let (_t, mut m) = root_with("[workspace]\nmembers = [\"apps/*\"]\n");
        m.ensure_workspace_member("apps/billing/native").unwrap();
        assert_eq!(
            m.text(),
            "[workspace]\nmembers = [\"apps/*\", \"apps/billing/native\"]\n"
        );
    }

    #[test]
    fn a_workspace_with_no_members_array_gains_one_listing_the_member() {
        let (_t, mut m) = root_with("[workspace]\nresolver = \"2\"\n");
        m.ensure_workspace_member("domain/billing").unwrap();
        let parsed: toml::Table = m.text().parse().expect("valid TOML");
        assert_eq!(
            parsed["workspace"]["resolver"].as_str(),
            Some("2"),
            "{parsed}"
        );
        assert_eq!(
            parsed["workspace"]["members"],
            toml::Value::Array(vec!["domain/billing".into()]),
            "{parsed}"
        );
    }

    #[test]
    fn a_manifest_with_no_workspace_table_gains_one_listing_the_member() {
        let (_t, mut m) = root_with("[package]\nname = \"x\"\n");
        m.ensure_workspace_member("domain/billing").unwrap();
        let parsed: toml::Table = m.text().parse().expect("valid TOML");
        assert_eq!(
            parsed["workspace"]["members"],
            toml::Value::Array(vec!["domain/billing".into()]),
            "{parsed}"
        );
    }

    #[test]
    fn members_that_are_not_an_array_are_refused() {
        let (_t, mut m) = root_with("[workspace]\nmembers = \"apps/*\"\n");
        let error = m
            .ensure_workspace_member("apps/billing")
            .expect_err("members is a string");
        assert!(
            matches!(&error, CliError::TomlParse { reason, .. }
                if reason.contains("`workspace.members` is not an array")),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_011");
        assert_eq!(error.http_status_code(), 500);
    }

    #[test]
    fn a_workspace_entry_that_is_not_a_table_is_refused_as_the_members_home() {
        let (_t, mut m) = root_with("workspace = 1\n");
        let error = m
            .ensure_workspace_member("apps/billing")
            .expect_err("workspace is a number");
        assert_not_a_table(&error, "workspace");
    }

    #[test]
    fn listing_workspace_members_writes_each_to_the_root_manifest() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        fs::write(&path, "[workspace]\nmembers = [\"apps/main\"]\n").unwrap();
        WorkspaceManifest::list_workspace_members(
            tmp.path(),
            &["apps/main/native", "apps/main/native/hooks"],
            SqlxSqlitePatch::Leave,
            &Ui::new(true),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[workspace]\nmembers = [\"apps/main\", \"apps/main/native\", \"apps/main/native/hooks\"]\n"
        );
    }

    #[test]
    fn listing_workspace_members_in_a_root_manifest_that_is_not_toml_is_refused() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("Cargo.toml"), "[workspace\n").unwrap();
        let error = list_main(tmp.path(), SqlxSqlitePatch::Leave).expect_err("not valid TOML");
        assert!(matches!(&error, CliError::TomlSyntax { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_103");
    }

    #[test]
    fn listing_workspace_members_leaves_the_root_manifest_as_it_was_when_one_is_refused() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        let body = "[workspace]\nmembers = \"apps/*\"\n";
        fs::write(&path, body).unwrap();
        let error =
            list_main(tmp.path(), SqlxSqlitePatch::Ensure).expect_err("members is a string");
        assert!(matches!(&error, CliError::TomlParse { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_011");
        assert_eq!(fs::read_to_string(&path).unwrap(), body);
    }

    #[test]
    fn listing_workspace_members_in_a_missing_root_manifest_is_a_file_error() {
        let tmp = TempDir::new().unwrap();
        let error = list_main(tmp.path(), SqlxSqlitePatch::Leave).expect_err("no file");
        assert!(matches!(&error, CliError::FileIo { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_102");
    }

    #[test]
    fn listing_workspace_members_is_a_span_naming_the_manifest_and_the_count() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("Cargo.toml"), "[workspace]\n").unwrap();
        let (listed, logs) = logged(|| {
            WorkspaceManifest::list_workspace_members(
                tmp.path(),
                &["apps/a", "apps/b"],
                SqlxSqlitePatch::Leave,
                &Ui::new(true),
            )
        });
        listed.unwrap();
        assert_span(
            &logs,
            "list_workspace_members",
            &[
                ("path", &tmp.path().join("Cargo.toml").display().to_string()),
                ("members", "2"),
                ("sqlx_sqlite", "Leave"),
            ],
        );
    }

    /// Lists `apps/main` in the workspace rooted at `root`, making the patch as `sqlx_sqlite`
    /// says.
    fn list_main(root: &Path, sqlx_sqlite: SqlxSqlitePatch) -> Result<(), CliError> {
        WorkspaceManifest::list_workspace_members(root, &["apps/main"], sqlx_sqlite, &Ui::new(true))
    }

    /// Makes sure the workspace rooted at `root` patches `sqlx-sqlite`, listing no member.
    fn ensure_patch_only(root: &Path) -> Result<(), CliError> {
        WorkspaceManifest::list_workspace_members(
            root,
            &[] as &[&str],
            SqlxSqlitePatch::Ensure,
            &Ui::new(true),
        )
    }

    #[test]
    fn listing_members_already_covered_and_leaving_the_patch_keeps_the_manifest_s_bytes() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        let body = "[workspace]\nmembers = [ \"apps/*\" ]   # mine\n";
        fs::write(&path, body).unwrap();
        list_main(tmp.path(), SqlxSqlitePatch::Leave).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), body);
    }

    #[test]
    fn a_member_and_the_sqlx_sqlite_patch_are_written_together() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        fs::write(&path, "[workspace]\nmembers = []\n").unwrap();
        list_main(tmp.path(), SqlxSqlitePatch::Ensure).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!(
                "[workspace]\nmembers = [\"apps/main\"]\n\n[patch.crates-io]\n{}",
                sqlx_sqlite_line()
            )
        );
    }

    #[test]
    fn a_refused_sqlx_sqlite_patch_leaves_the_members_unwritten() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        let body = "patch = 1\n\n[workspace]\nmembers = []\n";
        fs::write(&path, body).unwrap();
        let error = list_main(tmp.path(), SqlxSqlitePatch::Ensure).expect_err("patch is a number");
        assert_not_a_table(&error, "patch");
        assert_eq!(fs::read_to_string(&path).unwrap(), body);
    }

    #[test]
    fn leaving_the_patch_adds_no_sqlx_sqlite_line() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        fs::write(&path, "[workspace]\n").unwrap();
        list_main(tmp.path(), SqlxSqlitePatch::Leave).unwrap();
        assert!(
            !fs::read_to_string(&path).unwrap().contains("sqlx-sqlite"),
            "{path:?}"
        );
    }

    #[test]
    fn only_a_command_that_brings_sqlx_ensures_the_patch() {
        assert_eq!(SqlxSqlitePatch::when(true), SqlxSqlitePatch::Ensure);
        assert_eq!(SqlxSqlitePatch::when(false), SqlxSqlitePatch::Leave);
    }

    /// The `sqlx-sqlite` line a patched workspace carries, naming the framework's repository.
    fn sqlx_sqlite_line() -> String {
        format!("sqlx-sqlite = {{ git = \"{FUNDAMENTAL_GIT}\" }}\n")
    }

    #[test]
    fn a_workspace_with_no_patch_table_gains_one_holding_the_sqlx_sqlite_line() {
        let (_t, mut m) = root_with("[workspace]\nmembers = [\"apps/main\"]\n");
        assert!(m.ensure_sqlx_sqlite_patch().unwrap());
        assert_eq!(
            m.text(),
            format!(
                "[workspace]\nmembers = [\"apps/main\"]\n\n[patch.crates-io]\n{}",
                sqlx_sqlite_line()
            )
        );
    }

    #[test]
    fn the_sqlx_sqlite_line_joins_a_patch_table_that_holds_other_patches() {
        let (_t, mut m) = root_with(
            "[patch.crates-io]\nserde = { path = \"../serde\" }\n\n[profile.dev]\nopt-level = 1\n",
        );
        assert!(m.ensure_sqlx_sqlite_patch().unwrap());
        assert_eq!(
            m.text(),
            format!(
                "[patch.crates-io]\nserde = {{ path = \"../serde\" }}\n{}\n[profile.dev]\nopt-level = 1\n",
                sqlx_sqlite_line()
            )
        );
    }

    #[test]
    fn a_workspace_patching_sqlx_sqlite_by_git_or_by_path_is_left_as_it_is() {
        for body in [
            format!("[workspace]\n\n[patch.crates-io]\n{}", sqlx_sqlite_line()),
            "[patch.crates-io]\nsqlx-sqlite = { path = \"vendor/stub\" } # mine\n".to_owned(),
        ] {
            let (_t, mut m) = root_with(&body);
            assert!(!m.ensure_sqlx_sqlite_patch().unwrap(), "{body}");
            assert_eq!(m.text(), body);
        }
    }

    #[test]
    fn a_patch_entry_that_is_not_a_table_is_refused_as_the_sqlx_sqlite_home() {
        let (_t, mut m) = root_with("patch = 1\n");
        let error = m.ensure_sqlx_sqlite_patch().expect_err("patch is a number");
        assert_not_a_table(&error, "patch");
    }

    #[test]
    fn a_crates_io_patch_entry_that_is_not_a_table_is_refused_as_the_sqlx_sqlite_home() {
        let (_t, mut m) = root_with("[patch]\ncrates-io = 1\n");
        let error = m
            .ensure_sqlx_sqlite_patch()
            .expect_err("crates-io is a number");
        assert_not_a_table(&error, "patch.crates-io");
    }

    #[test]
    fn adding_the_sqlx_sqlite_patch_writes_it_to_the_root_manifest() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        fs::write(&path, "[workspace]\n").unwrap();
        ensure_patch_only(tmp.path()).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("[workspace]\n\n[patch.crates-io]\n{}", sqlx_sqlite_line())
        );
    }

    #[test]
    fn adding_the_sqlx_sqlite_patch_to_a_root_manifest_that_has_it_leaves_its_bytes() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("Cargo.toml");
        let body = "[patch.crates-io]\nsqlx-sqlite={path=\"stub\"}\n";
        fs::write(&path, body).unwrap();
        ensure_patch_only(tmp.path()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), body);
    }

    #[test]
    fn adding_the_sqlx_sqlite_patch_is_a_span_naming_the_manifest_that_logs_the_addition() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("Cargo.toml"), "[workspace]\n").unwrap();
        let (added, logs) = logged(|| ensure_patch_only(tmp.path()));
        added.unwrap();
        assert_span(
            &logs,
            "list_workspace_members",
            &[
                ("path", &tmp.path().join("Cargo.toml").display().to_string()),
                ("sqlx_sqlite", "Ensure"),
            ],
        );
        assert!(logs.contains("the workspace patches sqlx-sqlite"), "{logs}");
        assert!(logs.contains("added=true"), "{logs}");
    }

    #[test]
    fn a_sqlx_sqlite_patch_already_there_is_kept_and_logged() {
        let body = format!("[patch.crates-io]\n{}", sqlx_sqlite_line());
        let (tmp, mut m) = root_with(&body);
        let (added, logs) = logged(|| m.ensure_sqlx_sqlite_patch());
        assert!(!added.unwrap());
        assert_span(
            &logs,
            "ensure_sqlx_sqlite_patch",
            &[("path", &tmp.path().join("Cargo.toml").display().to_string())],
        );
        assert!(logs.contains("the workspace patches sqlx-sqlite"), "{logs}");
        assert!(logs.contains("added=false"), "{logs}");
    }

    #[test]
    fn adding_the_sqlx_sqlite_patch_to_a_root_manifest_that_is_not_toml_is_refused() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("Cargo.toml"), "[workspace\n").unwrap();
        let error = ensure_patch_only(tmp.path()).expect_err("not valid TOML");
        assert!(matches!(&error, CliError::TomlSyntax { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_103");
    }

    #[test]
    fn adding_the_sqlx_sqlite_patch_to_a_missing_root_manifest_is_a_file_error() {
        let tmp = TempDir::new().unwrap();
        let error = ensure_patch_only(tmp.path()).expect_err("no file");
        assert_file_io(&error, &tmp.path().join("Cargo.toml"));
    }

    #[test]
    fn globs_match_within_a_segment_as_cargo_reads_them() {
        assert!(covers("apps/*", "apps/billing"));
        assert!(covers("apps/*/", "apps/billing"));
        assert!(covers("apps/bill?ng", "apps/billing"));
        assert!(covers("apps/b*g", "apps/billing"));
        assert!(!covers("apps/*", "apps/billing/native"));
        assert!(!covers("apps/*", "crates/billing"));
        assert!(!covers("apps/b*x", "apps/billing"));
    }
}
