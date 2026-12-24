//! [`resolve_app_bin()`]: the binary name for a conventional per-app role.

use std::fs;
use std::path::Path;

use tracing::{debug, instrument};

use crate::helpers::Project;
use crate::{CliError, CliResult};

/// Resolve the binary carrying `role` for `app`: `<app>-<role>`, which cannot collide, else `<role>`.
/// A binary is one the manifest declares as a `[[bin]]`, or one cargo finds by itself under
/// `src/bin/`.
///
/// # Errors
/// [`CliError::FileIo`] if the package manifest cannot be read, [`CliError::AppBinMissing`] for neither.
#[instrument(skip(project), fields(app, role))]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
pub(crate) fn resolve_app_bin(project: &Project, app: &str, role: &str) -> CliResult<String> {
    let app_dir = project.app_dir(app);
    let manifest_path = app_dir.join("Cargo.toml");
    let text =
        fs::read_to_string(&manifest_path).map_err(|e| CliError::file_io(&manifest_path, e))?;

    let declared = bin_targets(&app_dir, &text);
    let prefixed = format!("{app}-{role}");

    if declared.iter().any(|name| name == &prefixed) {
        debug!(bin = %prefixed, "resolved the prefixed role binary");
        return Ok(prefixed);
    }
    if declared.iter().any(|name| name == role) {
        debug!(bin = role, "resolved the bare role binary");
        return Ok(role.to_string());
    }

    Err(CliError::AppBinMissing {
        app: app.to_string(),
        role: role.to_string(),
        prefixed,
        manifest: manifest_path.display().to_string(),
    })
}

/// Every binary target of the package at `dir`: each `[[bin]]` its manifest declares, and each
/// cargo finds by itself under `src/bin/`, unless the manifest says `autobins = false`.
fn bin_targets(dir: &Path, manifest: &str) -> Vec<String> {
    let mut names = bin_names(manifest);
    if finds_bins_itself(manifest) {
        names.extend(found_bins(&dir.join("src").join("bin")));
    }
    names
}

/// Whether cargo finds the binaries under `src/bin/` itself: it does unless `[package]` says
/// `autobins = false`.
fn finds_bins_itself(manifest: &str) -> bool {
    manifest
        .parse::<toml_edit::DocumentMut>()
        .ok()
        .and_then(|doc| doc.get("package")?.get("autobins")?.as_bool())
        .unwrap_or(true)
}

/// The binaries cargo finds in `bin_dir`: `<name>.rs`, and `<name>/main.rs`.
fn found_bins(bin_dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(bin_dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let name = if path.is_dir() {
                path.join("main.rs").is_file().then(|| path.file_name())?
            } else {
                (path.extension()? == "rs").then(|| path.file_stem())?
            };
            name?.to_str().map(str::to_string)
        })
        .collect()
}

/// The `name` of every `[[bin]]` target, parsed so `[package]`/`[[bench]]` names are not taken.
pub(crate) fn bin_names(manifest: &str) -> Vec<String> {
    let Ok(doc) = manifest.parse::<toml_edit::DocumentMut>() else {
        return Vec::new();
    };
    let Some(bins) = doc.get("bin").and_then(|item| item.as_array_of_tables()) else {
        return Vec::new();
    };
    bins.iter()
        .filter_map(|table| table.get("name")?.as_str().map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::assert_file_io;
    use std::fs;
    use tempfile::TempDir;

    fn project_with(app: &str, body: &str) -> (TempDir, Project) {
        let tmp = TempDir::new().expect("tempdir");
        fs::write(tmp.path().join("fun.toml"), "[project]\nname = \"p\"\n").expect("manifest");
        let app_dir = tmp.path().join("apps").join(app);
        fs::create_dir_all(&app_dir).expect("app dir");
        fs::write(app_dir.join("Cargo.toml"), body).expect("crate manifest");
        let project = Project::discover_from(tmp.path()).expect("discoverable");
        (tmp, project)
    }

    #[test]
    fn prefers_the_prefixed_binary() {
        let (_t, project) = project_with(
            "layer0",
            "[package]\nname = \"layer0\"\n\n[[bin]]\nname = \"layer0-migrate\"\npath = \"src/bin/migrate.rs\"\n",
        );
        assert_eq!(
            resolve_app_bin(&project, "layer0", "migrate").expect("resolved"),
            "layer0-migrate"
        );
    }

    #[test]
    fn falls_back_to_the_bare_role_for_a_single_app_project() {
        let (_t, project) = project_with(
            "main",
            "[package]\nname = \"main\"\n\n[[bin]]\nname = \"migrate\"\npath = \"src/bin/migrate.rs\"\n",
        );
        assert_eq!(
            resolve_app_bin(&project, "main", "migrate").expect("resolved"),
            "migrate"
        );
    }

    #[test]
    fn the_prefixed_name_wins_when_both_are_declared() {
        let (_t, project) = project_with(
            "layer0",
            "[package]\nname = \"layer0\"\n\n[[bin]]\nname = \"migrate\"\n\n[[bin]]\nname = \"layer0-migrate\"\n",
        );
        assert_eq!(
            resolve_app_bin(&project, "layer0", "migrate").expect("resolved"),
            "layer0-migrate"
        );
    }

    #[test]
    fn a_package_declaring_neither_names_both_candidates() {
        let (_t, project) = project_with(
            "layer0",
            "[package]\nname = \"layer0\"\n\n[[bin]]\nname = \"layer0\"\n",
        );
        let err = resolve_app_bin(&project, "layer0", "migrate").expect_err("no migrate binary");
        let CliError::AppBinMissing { role, prefixed, .. } = &err else {
            panic!("expected AppBinMissing, got {err:?}");
        };
        assert_eq!(role, "migrate");
        assert_eq!(prefixed, "layer0-migrate");
    }

    /// `layer0` with `manifest`, and each of `sources` an empty file under its `src/bin/`.
    fn project_with_sources(manifest: &str, sources: &[&str]) -> (TempDir, Project) {
        let (tmp, project) = project_with("layer0", manifest);
        let bin = project.app_dir("layer0").join("src").join("bin");
        for source in sources {
            let file = bin.join(source);
            fs::create_dir_all(file.parent().expect("a parent")).expect("bin dir");
            fs::write(file, "fn main() {}\n").expect("source");
        }
        (tmp, project)
    }

    #[test]
    fn a_binary_cargo_finds_under_src_bin_needs_no_declaration() {
        let (_t, project) = project_with_sources(
            "[package]\nname = \"layer0\"\n\n[[bin]]\nname = \"layer0\"\npath = \"src/main.rs\"\n",
            &["migrate.rs", "seed/main.rs", "notes.txt", "empty/readme.md"],
        );
        assert_eq!(
            resolve_app_bin(&project, "layer0", "migrate").expect("a file"),
            "migrate"
        );
        assert_eq!(
            resolve_app_bin(&project, "layer0", "seed").expect("a directory"),
            "seed"
        );
        for role in ["notes", "empty"] {
            assert!(resolve_app_bin(&project, "layer0", role).is_err(), "{role}");
        }
    }

    #[test]
    fn a_package_that_turns_autobins_off_has_only_its_declared_binaries() {
        let (_t, project) = project_with_sources(
            "[package]\nname = \"layer0\"\nautobins = false\n",
            &["migrate.rs"],
        );
        let err = resolve_app_bin(&project, "layer0", "migrate").expect_err("not a target");
        assert!(matches!(err, CliError::AppBinMissing { .. }), "{err:?}");
    }

    #[test]
    fn a_missing_manifest_is_a_file_io_error_naming_the_path() {
        let (_t, project) = project_with("layer0", "[package]\nname = \"layer0\"\n");
        let err = resolve_app_bin(&project, "absent", "migrate").expect_err("no such app");
        assert_file_io(&err, &project.app_dir("absent").join("Cargo.toml"));
    }

    #[test]
    fn only_bin_tables_are_considered() {
        let names = bin_names(
            "[package]\nname = \"layer0\"\n\n[[bench]]\nname = \"migrate\"\n\n[[bin]]\nname = \"layer0-commands\"\n",
        );
        assert_eq!(names, vec!["layer0-commands".to_string()]);
    }

    #[test]
    fn an_unparseable_manifest_declares_no_binaries() {
        assert!(bin_names("[[bin]\nname = ").is_empty());
    }
}
