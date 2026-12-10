//! [`MountSources`]: what a project's sources declare and mount, read without building.

use std::collections::BTreeSet;
use std::fs::{read_dir, read_to_string};
use std::path::Path;

use fundamental_stored_names::marker_name;
use syn::ext::IdentExt;
use syn::punctuated::Punctuated;
use syn::{
    Attribute, Expr, ExprLit, File, Item, ItemFn, ItemMod, Lit, Macro, Meta, Token, parse_file,
};
use tracing::{debug, instrument, warn};

use super::mount::Mount;
use super::{CrateManifest, StoredNameKind, UnknownMount};
use crate::CliError;

/// A function declared with `#[job]`, `#[slice]` or `#[projection]`.
#[derive(Debug)]
struct Declaration {
    kind: StoredNameKind,
    /// The crate that declares it, as code names it.
    krate: String,
    marker: String,
    name: String,
}

/// What the sources read so far declare and mount: each `#[job]`, `#[slice]` and
/// `#[projection]` function, and each marker listed in `mount_jobs!`, `mount_slices!` and
/// `mount_projections!`, with the crate it was found in.
#[derive(Debug, Default)]
pub(crate) struct MountSources {
    declarations: Vec<Declaration>,
    mounts: Vec<Mount>,
    /// The lists that could not be read.
    unread: Vec<UnknownMount>,
}

impl MountSources {
    /// Reads every `.rs` file under `dir` that belongs to a crate: one with a `Cargo.toml`
    /// that names a package in its directory or in one above it, up to `dir`. Build output
    /// and hidden directories are not read. A directory that is not there reads as empty, and
    /// a `Cargo.toml` under `dir` that cannot be read is logged and taken as not there.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when a directory or a source file cannot be read.
    pub(crate) fn read_tree(&mut self, dir: &Path) -> Result<(), CliError> {
        if !dir.is_dir() {
            debug!(dir = %dir.display(), "no such directory; nothing is read");
            return Ok(());
        }
        self.read_dir_of(dir, None)
    }

    /// The name code gives the crate whose `Cargo.toml` is in `dir`; none when `dir` holds no
    /// manifest, or one that names no package.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when the manifest cannot be read, [`CliError::TomlSyntax`] when it
    /// is not valid TOML.
    pub(crate) fn crate_at(dir: &Path) -> Result<Option<String>, CliError> {
        let path = dir.join("Cargo.toml");
        if !path.is_file() {
            return Ok(None);
        }
        let manifest = CrateManifest::load(&path)?;
        let name = manifest.package_name().map(|name| name.replace('-', "_"));
        if name.is_none() {
            debug!(path = %path.display(), "a Cargo.toml that names no package is no crate's");
        }
        Ok(name)
    }

    /// The markers the lists of the crate `krate` hold.
    pub(crate) fn mounts_of<'s>(&'s self, krate: &'s str) -> impl Iterator<Item = &'s Mount> {
        self.mounts
            .iter()
            .filter(move |mount| mount.krate() == krate)
    }

    /// The lists of the crate `krate` that could not be read.
    pub(crate) fn unread_of<'s>(
        &'s self,
        krate: &'s str,
    ) -> impl Iterator<Item = &'s UnknownMount> {
        self.unread.iter().filter(move |unread| {
            matches!(unread, UnknownMount::ListNotRead { krate: of, .. } if of == krate)
        })
    }

    /// The stored name of the declaration `mount` lists, or why it cannot be told.
    ///
    /// A path that starts with a crate's name is looked up in that crate, and one that does
    /// not in `app_crate` first; a marker found nowhere that way is looked up in every crate.
    pub(crate) fn name_of(&self, mount: &Mount, app_crate: &str) -> Result<String, UnknownMount> {
        let declared: Vec<&Declaration> = self
            .declarations
            .iter()
            .filter(|declaration| {
                declaration.kind == mount.kind() && declaration.marker == mount.marker()
            })
            .collect();
        let near = match mount.first() {
            Some("crate" | "self" | "super") | None => app_crate,
            Some(krate) => krate,
        };
        let nearby: Vec<&Declaration> = declared
            .iter()
            .copied()
            .filter(|declaration| declaration.krate == near)
            .collect();
        let candidates = if nearby.is_empty() { declared } else { nearby };
        let names: BTreeSet<&str> = candidates
            .iter()
            .map(|declaration| declaration.name.as_str())
            .collect();
        let mut names = names.into_iter();
        match (names.next(), names.next()) {
            (Some(name), None) => Ok(name.to_owned()),
            (None, _) => Err(UnknownMount::NotDeclared {
                kind: mount.kind(),
                path: mount.path().to_owned(),
                marker: mount.marker().to_owned(),
            }),
            (Some(one), Some(other)) => Err(UnknownMount::DeclaredTwice {
                kind: mount.kind(),
                path: mount.path().to_owned(),
                marker: mount.marker().to_owned(),
                one: one.to_owned(),
                other: other.to_owned(),
            }),
        }
    }

    /// Reads `dir`, which lies in `krate` unless it holds a crate of its own.
    #[instrument(level = "debug", skip(self, dir), fields(dir = %dir.display()))]
    fn read_dir_of(&mut self, dir: &Path, krate: Option<&str>) -> Result<(), CliError> {
        let own = crate_in_tree(dir);
        let krate = own.as_deref().or(krate);
        let mut entries = Vec::new();
        for entry in read_dir(dir).map_err(|e| CliError::file_io(dir, e))? {
            entries.push(entry.map_err(|e| CliError::file_io(dir, e))?.path());
        }
        entries.sort();
        for path in entries {
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            let directory = path.is_dir();
            let skipped = file_name.starts_with('.') || file_name == "target";
            if directory && !skipped {
                self.read_dir_of(&path, krate)?;
            } else if !directory
                && let Some(krate) = krate
                && path.extension().is_some_and(|extension| extension == "rs")
            {
                self.read_file(&path, krate)?;
            }
        }
        Ok(())
    }

    /// Reads the declarations and mount lists of the source file at `path`, one of `krate`'s.
    /// A file that does not parse is cargo's to report and is skipped.
    #[instrument(level = "debug", skip(self, path), fields(path = %path.display()))]
    fn read_file(&mut self, path: &Path, krate: &str) -> Result<(), CliError> {
        let text = read_to_string(path).map_err(|e| CliError::file_io(path, e))?;
        if let Some(file) = parsed(&text) {
            self.read_items(&file.items, krate);
        }
        Ok(())
    }

    fn read_items(&mut self, items: &[Item], krate: &str) {
        for item in items {
            match item {
                Item::Fn(function) => self.declarations.extend(declaration(function, krate)),
                Item::Macro(invocation) => self.read_mounts(&invocation.mac, krate),
                Item::Mod(ItemMod {
                    content: Some((_, items)),
                    ..
                }) => self.read_items(items, krate),
                _ => {}
            }
        }
    }

    /// Keeps what `invocation` mounts when it is one of the three mount lists; a list that is
    /// not markers and one `retired = ["…"]` is kept as not read.
    fn read_mounts(&mut self, invocation: &Macro, krate: &str) {
        let kind = invocation
            .path
            .segments
            .last()
            .and_then(|last| StoredNameKind::of_mount_macro(&last.ident.to_string()));
        let Some(kind) = kind else {
            return;
        };
        match Mount::of_list(invocation, kind, krate) {
            Ok(listed) => self.mounts.extend(listed),
            Err(error) => {
                warn!(krate, mount_macro = kind.mount_macro(), %error, "a mount list could not be read");
                self.unread.push(UnknownMount::ListNotRead {
                    kind,
                    krate: krate.to_owned(),
                    problem: error.to_string(),
                });
            }
        }
    }
}

/// `text` as a source file; one that does not parse is logged, in the span of the file being
/// read, and is none.
fn parsed(text: &str) -> Option<File> {
    parse_file(text)
        .inspect_err(|error| debug!(%error, "skipped a file that does not parse"))
        .ok()
}

/// The crate of `dir`, a directory under a tree being read. A manifest that cannot be read
/// is logged with its cause and taken as not there, so the sources below it are read as the
/// crate's above.
fn crate_in_tree(dir: &Path) -> Option<String> {
    match MountSources::crate_at(dir) {
        Ok(krate) => krate,
        Err(error) => {
            warn!(dir = %dir.display(), %error, "a Cargo.toml could not be read; taken as not there");
            None
        }
    }
}

/// The declaration `function` makes, when it carries `#[job]`, `#[slice]` or `#[projection]`
/// with arguments that can be read.
fn declaration(function: &ItemFn, krate: &str) -> Option<Declaration> {
    let (kind, attribute) = function.attrs.iter().find_map(|attribute| {
        let last = attribute.path().segments.last()?;
        let kind = StoredNameKind::of_word(&last.ident.to_string())?;
        Some((kind, attribute))
    })?;
    let function_name = function.sig.ident.unraw().to_string();
    let given = match given_name(attribute) {
        Ok(given) => given,
        Err(error) => {
            debug!(function = %function_name, %error, "skipped a declaration whose arguments do not parse");
            return None;
        }
    };
    Some(Declaration {
        kind,
        krate: krate.to_owned(),
        marker: marker_name(&function_name),
        name: given.unwrap_or(function_name),
    })
}

/// The name `attribute` gives its declaration: `name = "…"`, or the name alone as its last
/// argument.
fn given_name(attribute: &Attribute) -> syn::Result<Option<String>> {
    if matches!(attribute.meta, Meta::Path(_)) {
        return Ok(None);
    }
    let arguments = attribute.parse_args_with(Punctuated::<Expr, Token![,]>::parse_terminated)?;
    let mut given = None;
    for argument in &arguments {
        match argument {
            Expr::Assign(assign) => {
                if let (Expr::Path(key), Some(name)) = (&*assign.left, string_of(&assign.right))
                    && key.path.is_ident("name")
                {
                    given = Some(name);
                }
            }
            other => {
                if let Some(name) = string_of(other) {
                    given = Some(name);
                }
            }
        }
    }
    Ok(given)
}

fn string_of(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Str(text),
            ..
        }) => Some(text.value()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental_stored_names::GIVEN_NAME_CASES;
    use tempfile::TempDir;

    use super::*;
    use crate::helpers::{assert_span, logged};

    fn crate_dir(manifest: Option<&str>) -> TempDir {
        let dir = TempDir::new().expect("tempdir");
        if let Some(manifest) = manifest {
            fs::write(dir.path().join("Cargo.toml"), manifest).expect("write");
        }
        dir
    }

    #[test]
    fn each_attribute_of_the_shared_cases_gives_the_name_the_macros_read_from_it() {
        for case in GIVEN_NAME_CASES {
            let attribute = case.parsed().expect(case.attribute);
            let given = given_name(&attribute).expect(case.attribute);
            assert_eq!(given.as_deref(), case.given, "{}", case.attribute);
        }
    }

    #[test]
    fn a_directory_without_a_manifest_is_no_crate() {
        let dir = crate_dir(None);
        assert_eq!(MountSources::crate_at(dir.path()).expect("readable"), None);
    }

    #[test]
    fn a_crate_is_named_as_code_names_its_package() {
        let dir = crate_dir(Some("[package]\nname = \"domain-shop\"\n"));
        assert_eq!(
            MountSources::crate_at(dir.path()).expect("readable"),
            Some("domain_shop".to_owned())
        );
    }

    #[test]
    fn a_manifest_that_names_no_package_is_no_crate() {
        let dir = crate_dir(Some("[workspace]\nmembers = []\n"));
        assert_eq!(MountSources::crate_at(dir.path()).expect("readable"), None);
    }

    #[test]
    fn a_directory_that_cannot_be_read_is_refused_in_its_span_and_not_logged() {
        let dir = crate_dir(None);
        let gone = dir.path().join("gone");
        let (refused, logs) = logged(|| MountSources::default().read_dir_of(&gone, None));
        let err = refused.expect_err("there is no such directory");
        assert!(matches!(err, CliError::FileIo { .. }), "{err:?}");
        let opened = logs
            .lines()
            .find(|line| line.contains("read_dir_of{") && line.ends_with(": new"))
            .unwrap_or_else(|| panic!("no read_dir_of span: {logs}"));
        assert_span(
            opened,
            "read_dir_of",
            &[("dir", &gone.display().to_string())],
        );
        assert!(!logs.contains(" ERROR "), "{logs}");
    }

    #[test]
    fn a_manifest_that_is_not_toml_is_refused() {
        let dir = crate_dir(Some("[package\n"));
        let err = MountSources::crate_at(dir.path()).expect_err("not TOML");
        assert!(matches!(err, CliError::TomlSyntax { .. }), "{err:?}");
    }
}
