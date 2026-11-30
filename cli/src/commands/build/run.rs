//! `fun build`: compile the app's web bundle, native shell and server binary.

use std::process::Command;

use tracing::instrument;

use super::native::{self, NativePlatform};
use super::web::build_bundle;
use super::{BuildArgs, BuildCommand, BuildSurface, wasm};
use crate::helpers::{Manifest, Project};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext, Surface};

/// Execute `fun build`.
///
/// # Errors
/// A [`CliError`] for no or an ambiguous app, a failed web bundle, or a failed `cargo build`.
/// Its span is the one that logs it.
#[instrument(
    skip_all,
    fields(app = ?args.app, release = args.release, surface = ?args.surface),
    err(Debug)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
pub(crate) fn run(args: BuildArgs, ctx: &CommandContext) -> CliResult<()> {
    let project = Project::discover()?;
    build(args, &project, ctx)
}

/// What `fun build` does in `project`, for `fun package` to build with. Its span carries the
/// app, the profile and the surface; an error is left to the calling command's span to log, so it is
/// logged once.
///
/// # Errors
/// What [`run`] refuses.
#[instrument(
    level = "debug",
    skip_all,
    fields(app = ?args.app, release = args.release, surface = ?args.surface)
)]
pub(crate) fn build(args: BuildArgs, project: &Project, ctx: &CommandContext) -> CliResult<()> {
    let ui = ctx.ui();

    if let Some(BuildCommand::Wasm(wasm_args)) = args.target {
        return wasm::run(wasm_args, project, ui);
    }

    let manifest = Manifest::load(&project.manifest_path())?;
    let app = manifest.resolve_app(args.app)?;

    let builds_web =
        manifest.has_surface(&app, Surface::Web) && args.surface != Some(BuildSurface::Native);

    if builds_web {
        let css = manifest.web_css_command(&app);
        build_bundle(project, &app, args.release, css.as_deref(), ui)?;
    }

    // Against what the app declares, so `--surface web --bundle` is still refused.
    let declares_native = manifest.has_surface(&app, Surface::Native);
    if !declares_native && (args.bundle || args.platform != NativePlatform::Desktop) {
        return Err(CliError::SurfaceNotDeclared {
            app: app.clone(),
            surface: "native".to_string(),
        });
    }

    if declares_native && args.surface != Some(BuildSurface::Web) {
        let css = manifest.web_css_command(&app);
        native::build_native_bundle(project, &app, args.release, css.as_deref(), ui)?;
        match (args.platform, args.bundle) {
            (NativePlatform::Desktop, false) => {
                native::cargo_build_native(project, &app, args.release, ui)?;
            }
            (platform, _) => {
                native::cargo_tauri_build(project, &app, platform, args.release, ui)?;
            }
        }
        if args.bundle || args.platform != NativePlatform::Desktop {
            return Ok(());
        }
    }

    if !has_server_binary(&manifest, &app) {
        return Ok(());
    }
    cargo_build(project, &app, args.release, ui)
}

/// A native-only app crate is a library hosted by its `native/` sibling.
fn has_server_binary(manifest: &Manifest, app: &str) -> bool {
    [
        Surface::Worker,
        Surface::Socket,
        Surface::Api,
        Surface::Web,
        Surface::Sync,
    ]
    .into_iter()
    .any(|surface| manifest.has_surface(app, surface))
}

/// Compile the app's crate with `cargo build -p <crate>`.
///
/// # Errors
/// [`CliError::BuildFailed`] if it exits non-zero, [`CliError::Io`] if it cannot be launched.
fn cargo_build(project: &Project, app: &str, release: bool, ui: &Ui) -> CliResult<()> {
    let crate_name = app.replace('-', "_");
    ui.section(format!("Building {app}"));
    ui.detail(format!(
        "profile: {}",
        if release { "release" } else { "debug" }
    ));

    let mut cargo = Command::new("cargo");
    cargo
        .arg("build")
        .arg("-p")
        .arg(&crate_name)
        .current_dir(project.root());
    if release {
        cargo.arg("--release");
    }
    let status = cargo.status().map_err(|e| CliError::Io {
        path: "cargo".to_string(),
        reason: format!("could not run cargo build: {e}"),
    })?;
    if !status.success() {
        return Err(CliError::BuildFailed {
            code: status.code().unwrap_or(-1),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use fundamental::core::Error as _;
    use tempfile::TempDir;

    use super::*;
    use crate::helpers::logged;

    #[test]
    fn an_app_the_manifest_lacks_opens_a_debug_span_naming_it_and_logs_no_error() {
        let tmp = TempDir::new().expect("tempdir");
        fs::write(
            tmp.path().join("fun.toml"),
            "[project]\nname = \"p\"\n\n[apps.main]\nworker = {}\n",
        )
        .expect("manifest");
        let project = Project::discover_from(tmp.path()).expect("discoverable");
        let ctx = CommandContext::new(true);

        let (answer, logs) =
            logged(|| build(BuildArgs::release("ghost".to_owned()), &project, &ctx));

        let error = answer.expect_err("no such app");
        assert!(matches!(error, CliError::AppNotFound { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_009");
        assert_eq!(error.http_status_code(), 400);
        let opened = logs
            .lines()
            .find(|line| line.contains("build{"))
            .unwrap_or_else(|| panic!("no build span: {logs}"));
        assert!(opened.contains("DEBUG"), "{logs}");
        assert!(opened.contains("app=Some(\"ghost\")"), "{logs}");
        assert!(opened.contains("release=true"), "{logs}");
        assert!(opened.contains("surface=Some(Web)"), "{logs}");
        assert!(!logs.contains("ERROR"), "{logs}");
    }
}
