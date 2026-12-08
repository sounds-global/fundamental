//! `fun build`: compile the app's web bundle, native shell and server binary.

use std::process::Command;

use tracing::instrument;

use super::native::{self, NativePlatform};
use super::web::build_bundle;
use super::{BuildArgs, BuildCommand, BuildSurface, build_step, wasm};
use crate::helpers::{Manifest, Project, record_names};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext, Surface};

/// Execute `fun build`; `fun package` builds through it too.
///
/// # Errors
/// A [`CliError`] for no or an ambiguous app, a `names.lock` that cannot be read or written, a
/// failed web bundle, or a failed `cargo build`.
#[instrument(
    skip_all,
    fields(app = ?args.app, release = args.release, surface = ?args.surface)
)]
pub(crate) fn run(args: BuildArgs, ctx: &CommandContext) -> CliResult<()> {
    let project = Project::discover()?;
    let ui = ctx.ui();

    if let Some(BuildCommand::Wasm(wasm_args)) = args.target {
        return wasm::run(wasm_args, &project, ui);
    }

    let manifest = Manifest::load(&project.manifest_path())?;
    let app = manifest.resolve_app(args.app)?;

    // Before anything compiles, so the build reads the names it is about to mount.
    let names_of = manifest.instance_base(&app).unwrap_or_else(|| app.clone());
    record_names(&project, &names_of, ui)?;

    let builds_web =
        manifest.has_surface(&app, Surface::Web) && args.surface != Some(BuildSurface::Native);

    if builds_web {
        let css = manifest.web_css_command(&app);
        build_bundle(&project, &app, args.release, css.as_deref(), ui)?;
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
        native::build_native_bundle(&project, &app, args.release, css.as_deref(), ui)?;
        match (args.platform, args.bundle) {
            (NativePlatform::Desktop, false) => {
                native::cargo_build_native(&project, &app, args.release, ui)?;
            }
            (platform, _) => {
                native::cargo_tauri_build(&project, &app, platform, args.release, ui)?;
            }
        }
        if args.bundle || args.platform != NativePlatform::Desktop {
            return Ok(());
        }
    }

    if !has_server_binary(&manifest, &app) {
        return Ok(());
    }
    cargo_build(&project, &app, args.release, ui)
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
/// [`CliError::BuildFailed`] if it exits non-zero, [`CliError::CommandSpawn`] if it cannot be
/// started.
#[instrument(skip(project, ui))]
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
    build_step("cargo build", &mut cargo)
}
