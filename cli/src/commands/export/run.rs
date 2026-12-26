//! `fun export`: build an app's web bundle, then have the app write itself as a static site.

use std::path::{Path, PathBuf};
use std::process::Command;

use tracing::instrument;

use super::ExportArgs;
use crate::commands::build::{self, BuildArgs};
use crate::helpers::{Manifest, Project, cargo_target_dir, resolve_main_bin, run_program};
use crate::{CliError, CliResult, CommandContext, Surface};

/// Build the app's web surface, then run its binary with `export <folder>`: the app starts as it
/// does to serve, short of listening, and writes every page and file it serves into the folder.
///
/// # Errors
/// [`CliError::SurfaceNotDeclared`] for an app with no web surface, what `fun build` refuses,
/// [`CliError::CommandSpawn`] when `cargo` cannot be started, and [`CliError::ExportFailed`]
/// when the app refuses the export: its own log names the page and why.
#[instrument(skip_all, fields(app = ?args.app, out = ?args.out, base = ?args.base, release = args.release))]
pub(crate) fn run(args: ExportArgs, ctx: &CommandContext) -> CliResult<()> {
    let project = Project::discover()?;
    let manifest = Manifest::load(&project.manifest_path())?;
    let app = manifest.resolve_app(args.app)?;
    if !manifest.has_surface(&app, Surface::Web) {
        return Err(CliError::SurfaceNotDeclared {
            app,
            surface: "web".to_string(),
        });
    }

    // The bundle, the stylesheet and the assets the export copies, and the binary that writes it.
    build::run(BuildArgs::web(app.clone(), args.release), ctx)?;

    let out = match args.out {
        Some(out) => absolute(&out)?,
        None => cargo_target_dir(project.root())?.join("export").join(&app),
    };
    let bin = resolve_main_bin(&project, &app)?;
    let cargo_args = cargo_args(&app, &bin, args.release, &out, args.base.as_deref());

    let ui = ctx.ui();
    ui.section(format!("Exporting {app}"));
    ui.detail(format!("cargo {}", cargo_args.join(" ")));
    let status = run_program(
        "cargo",
        Command::new("cargo")
            .args(&cargo_args)
            .current_dir(project.root()),
    )?;
    if !status.success() {
        return Err(CliError::ExportFailed {
            code: status.code().unwrap_or(1),
        });
    }
    ui.detail(format!("site: {}", out.display()));
    Ok(())
}

/// `out` from the directory `fun` was run in, since the app's binary runs from the project root.
fn absolute(out: &Path) -> CliResult<PathBuf> {
    std::path::absolute(out).map_err(|e| CliError::file_io(out, e))
}

fn cargo_args(app: &str, bin: &str, release: bool, out: &Path, base: Option<&str>) -> Vec<String> {
    let mut args = vec![
        "run".to_string(),
        "-p".to_string(),
        app.replace('-', "_"),
        "--bin".to_string(),
        bin.to_string(),
    ];
    if release {
        args.push("--release".to_string());
    }
    args.push("--".to_string());
    args.push("export".to_string());
    args.push(out.display().to_string());
    if let Some(base) = base {
        args.push("--base".to_string());
        args.push(base.to_string());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_apps_binary_is_run_with_export_and_the_folder() {
        assert_eq!(
            cargo_args("my-site", "my_site", false, Path::new("/tmp/site"), None),
            [
                "run",
                "-p",
                "my_site",
                "--bin",
                "my_site",
                "--",
                "export",
                "/tmp/site"
            ]
        );
    }

    #[test]
    fn a_release_export_runs_the_release_binary() {
        let args = cargo_args("www", "www", true, Path::new("/tmp/site"), None);
        assert_eq!(args[5], "--release");
        assert_eq!(&args[6..], ["--", "export", "/tmp/site"]);
    }

    #[test]
    fn a_base_path_is_handed_to_the_apps_binary() {
        let args = cargo_args("www", "www", false, Path::new("/tmp/site"), Some("/docs"));
        assert_eq!(&args[5..], ["--", "export", "/tmp/site", "--base", "/docs"]);
    }

    #[test]
    fn a_relative_folder_is_taken_from_where_fun_was_run() {
        let out = absolute(Path::new("site")).expect("a path");
        assert!(out.is_absolute(), "{}", out.display());
        assert!(out.ends_with("site"), "{}", out.display());
    }
}
