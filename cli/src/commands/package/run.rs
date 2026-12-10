//! `fun package`: build an app for release and pack it into one verifiable tar.zst.

use std::fs::read_to_string;
use std::path::PathBuf;

use fundamental_package::{
    FileMode, PackageEntry, PackageManifest, PackageProfile, PackedPath, write_package,
};
use tracing::instrument;

use super::PackageArgs;
use super::tree_entries::tree_entries;
use crate::commands::build::{self, BuildArgs};
use crate::helpers::{Manifest, Project, bin_names, cargo_target_dir, create_parent_dirs, git};
use crate::{CliError, CliResult, CommandContext};

/// Build the app, pack it, and say where the package is and its digest.
///
/// # Errors
/// [`CliError::PackageFromChangedTree`] (`CLI_072`), what `fun build --release` refuses,
/// [`CliError::FileIo`] (`CLI_102`) when the app's files or the package's directory cannot be read
/// or created, or a package refused by its bounds, paths or files (`PKG_0xx`).
#[instrument(skip_all, fields(app = ?args.app, out = ?args.out))]
pub(crate) fn run(args: PackageArgs, ctx: &CommandContext) -> CliResult<()> {
    let project = Project::discover()?;
    let ui = ctx.ui();
    let manifest = Manifest::load(&project.manifest_path())?;
    let app = manifest.resolve_app(args.app)?;
    let profile = PackageProfile::Production;

    refuse_a_changed_tree(&project)?;
    build::run(BuildArgs::release(app.clone()), ctx)?;
    refuse_a_changed_tree(&project)?;
    let commit = git(project.root(), &["rev-parse", "HEAD"])?;

    ui.section(format!("Packing {app} ({})", profile.as_str()));
    let entries = entries(&project, &app)?;
    let packed = PackageManifest::measure(&app, profile, &commit, &entries)?;
    let out = match args.out {
        Some(out) => out,
        None => default_out(&project, &app, profile, &commit)?,
    };
    create_parent_dirs(&out)?;
    let written = write_package(&packed, &entries, &out, profile.bounds())?;

    ui.detail(format!("package: {}", written.path.display()));
    ui.detail(format!("blake3:  {}", written.digest));
    ui.detail(format!(
        "{} files, {} bytes packed, {} unpacked, commit {commit}",
        written.manifest.files().len(),
        written.packed,
        written.unpacked
    ));
    Ok(())
}

/// Refuses a checkout that differs from its commit, which the package names.
///
/// # Errors
/// [`CliError::PackageFromChangedTree`] naming the changes.
#[instrument(level = "debug", skip(project), fields(root = %project.root().display()))]
fn refuse_a_changed_tree(project: &Project) -> CliResult<()> {
    let changes = git(project.root(), &["status", "--porcelain"])?;
    if changes.is_empty() {
        return Ok(());
    }
    Err(CliError::PackageFromChangedTree {
        changes: changes.lines().take(10).collect::<Vec<_>>().join("; "),
    })
}

/// The app's binaries, browser bundle and migrations; never the project's settings.
///
/// # Errors
/// [`CliError::FileIo`] for an unreadable `Cargo.toml` or package directory, or a name a package
/// cannot hold.
#[instrument(level = "debug", skip(project), fields(root = %project.root().display()))]
fn entries(project: &Project, app: &str) -> CliResult<Vec<PackageEntry>> {
    let release = cargo_target_dir(project.root())?.join("release");
    let mut entries = Vec::new();
    for bin in app_bins(project, app)? {
        entries.push(PackageEntry {
            source: release.join(&bin),
            path: PackedPath::parse(&format!("bin/{bin}"))?,
            mode: FileMode::Executable,
        });
    }
    let app_dir = project.app_dir(app);
    entries.extend(tree_entries(&app_dir.join("dist"), "share/dist")?);
    entries.extend(tree_entries(
        &app_dir.join("migrations"),
        "share/migrations",
    )?);
    Ok(entries)
}

/// The app crate's `[[bin]]`s, or the one named for the crate.
///
/// # Errors
/// [`CliError::FileIo`] naming the app's `Cargo.toml` when it cannot be read.
#[instrument(level = "debug", skip(project), fields(root = %project.root().display()))]
fn app_bins(project: &Project, app: &str) -> CliResult<Vec<String>> {
    let path = project.app_dir(app).join("Cargo.toml");
    let text = read_to_string(&path).map_err(|e| CliError::file_io(&path, e))?;
    let bins = bin_names(&text);
    Ok(if bins.is_empty() {
        vec![app.replace('-', "_")]
    } else {
        bins
    })
}

/// `target/package/<app>-<profile>-<commit, 12 digits>.tar.zst`.
///
/// # Errors
/// As [`cargo_target_dir`].
#[instrument(
    level = "debug",
    skip(project, profile),
    fields(root = %project.root().display(), profile = profile.as_str())
)]
fn default_out(
    project: &Project,
    app: &str,
    profile: PackageProfile,
    commit: &str,
) -> CliResult<PathBuf> {
    let short = &commit[..commit.len().min(12)];
    Ok(cargo_target_dir(project.root())?
        .join("package")
        .join(format!("{app}-{}-{short}.tar.zst", profile.as_str())))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental::core::Error as _;
    use fundamental_package::PackageProfile;
    use tempfile::TempDir;

    use super::{app_bins, default_out, refuse_a_changed_tree};
    use crate::CliError;
    use crate::helpers::{Project, assert_file_io, assert_span, git, logged};

    fn project() -> (TempDir, Project) {
        let tmp = TempDir::new().expect("tempdir");
        fs::write(tmp.path().join("fun.toml"), "[project]\n").expect("fun.toml");
        let project = Project::discover_from(tmp.path()).expect("a project");
        (tmp, project)
    }

    #[test]
    fn an_app_without_bins_is_packed_under_its_crate_name() {
        let (_t, project) = project();
        let app_dir = project.app_dir("acme-web");
        fs::create_dir_all(&app_dir).expect("app dir");
        fs::write(
            app_dir.join("Cargo.toml"),
            "[package]\nname = \"acme-web\"\n",
        )
        .expect("write");

        assert_eq!(app_bins(&project, "acme-web").expect("read"), ["acme_web"]);
    }

    #[test]
    fn a_missing_app_manifest_is_a_file_io_error_naming_it() {
        let (_t, project) = project();

        let err = app_bins(&project, "absent").expect_err("no Cargo.toml");

        assert_file_io(&err, &project.app_dir("absent").join("Cargo.toml"));
    }

    #[test]
    fn a_changed_tree_is_refused_in_a_span_naming_its_root() {
        let (_t, project) = project();
        git(project.root(), &["init", "-q", "-b", "main"]).expect("git init");

        let (refused, logs) = logged(|| refuse_a_changed_tree(&project));

        let err = refused.expect_err("an untracked fun.toml is a changed tree");
        assert!(
            matches!(err, CliError::PackageFromChangedTree { .. }),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_072");
        assert_span(
            &logs,
            "refuse_a_changed_tree",
            &[("root", &project.root().display().to_string())],
        );
    }

    #[test]
    fn a_package_path_without_a_workspace_manifest_is_a_span_naming_the_app_and_commit() {
        let (_t, project) = project();

        let (out, logs) =
            logged(|| default_out(&project, "acme-web", PackageProfile::Production, "0123abcd"));

        let err = out.expect_err("cargo metadata finds no workspace manifest");
        assert!(
            matches!(err, CliError::CargoMetadataFailed { .. }),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_106");
        assert_span(
            &logs,
            "default_out",
            &[
                ("app", "\"acme-web\""),
                ("commit", "\"0123abcd\""),
                ("root", &project.root().display().to_string()),
                ("profile", "\"production\""),
            ],
        );
    }
}
