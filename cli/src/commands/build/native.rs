//! The native-surface builder, shared by `fun build` and `fun dev`: webview bundle and host crate.

use std::fs::copy;
use std::path::Path;
use std::process::Command;

use clap::ValueEnum;
use tracing::{debug, instrument};

use crate::helpers::{Project, capture_program};
use crate::ui::Ui;
use crate::{CliError, CliResult};

use super::build_step;
use super::web::build_bundle_into;

/// Where a native app runs or packages: the host desktop OS, iOS, or Android
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum NativePlatform {
    /// The host desktop OS (plain cargo, no extra tooling)
    Desktop,
    /// iOS via the Tauri CLI
    Ios,
    /// Android via the Tauri CLI
    Android,
}

impl NativePlatform {
    pub(crate) fn tauri_name(self) -> Option<&'static str> {
        match self {
            Self::Desktop => None,
            Self::Ios => Some("ios"),
            Self::Android => Some("android"),
        }
    }
}

/// Build the `app`'s webview bundle into `apps/<app>/native/dist`, with its stylesheet.
///
/// # Errors
/// As [`build_bundle_into`], plus [`CliError::FileIo`] if the stylesheet copy fails.
pub(crate) fn build_native_bundle(
    project: &Project,
    app: &str,
    release: bool,
    css_command: Option<&str>,
    ui: &Ui,
) -> CliResult<()> {
    let out_dir = native_dir(project, app).join("dist");
    build_bundle_into(
        project,
        app,
        release,
        css_command,
        ui,
        "tauri",
        &out_dir,
        &[],
    )?;

    if css_command.is_some() {
        let css = project.app_dir(app).join("dist").join("app.css");
        if css.exists() {
            copy(&css, out_dir.join("app.css")).map_err(|e| CliError::file_io(&css, e))?;
        }
    }
    Ok(())
}

pub(crate) fn native_dir(project: &Project, app: &str) -> std::path::PathBuf {
    project.app_dir(app).join("native")
}

pub(crate) fn native_crate_name(app: &str) -> String {
    format!("{}_native", app.replace('-', "_"))
}

/// Compile the native host crate for desktop with `cargo build`.
///
/// # Errors
/// [`CliError::BuildFailed`] if it exits non-zero, [`CliError::CommandSpawn`] if it cannot be
/// started.
#[instrument(skip(project, ui))]
pub(crate) fn cargo_build_native(
    project: &Project,
    app: &str,
    release: bool,
    ui: &Ui,
) -> CliResult<()> {
    let crate_name = native_crate_name(app);
    ui.section(format!("Building {app}'s native host"));
    ui.detail(format!(
        "profile: {}",
        if release { "release" } else { "debug" }
    ));
    ui.note("desktop installers: `fun build <app> --bundle`; mobile artifacts: `fun build <app> --platform ios|android`");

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

/// Package through `cargo tauri build` or `cargo tauri ios|android build`, initialising `gen/` first.
///
/// # Errors
/// [`CliError::TauriCliMissing`], [`CliError::BuildFailed`] or [`CliError::CommandSpawn`].
#[instrument(skip(project, ui))]
pub(crate) fn cargo_tauri_build(
    project: &Project,
    app: &str,
    platform: NativePlatform,
    release: bool,
    ui: &Ui,
) -> CliResult<()> {
    ensure_tauri_cli()?;
    let native_dir = native_dir(project, app);

    let mut args: Vec<&str> = vec!["tauri"];
    match platform.tauri_name() {
        Some(mobile) => {
            ensure_mobile_project(&native_dir, app, mobile, release, ui)?;
            args.push(mobile);
            ui.section(format!("Packaging {app} for {mobile}"));
        }
        None => ui.section(format!("Packaging {app} desktop installers")),
    }
    args.push("build");
    if !release {
        args.push("--debug");
    }
    ui.detail(format!(
        "profile: {}",
        if release { "release" } else { "debug" }
    ));

    build_step(
        "cargo tauri build",
        Command::new("cargo").args(&args).current_dir(&native_dir),
    )
}

/// Ensure the Tauri CLI is installed (`cargo tauri`).
///
/// # Errors
/// [`CliError::TauriCliMissing`] with the install command when absent.
#[instrument]
pub(crate) fn ensure_tauri_cli() -> CliResult<()> {
    let available = capture_program(
        "cargo tauri",
        Command::new("cargo").args(["tauri", "--version"]),
    )
    .map(|out| out.status.success())
    .inspect_err(|error| debug!(%error, "cargo could not start, so the Tauri CLI is absent"))
    .unwrap_or(false);
    if available {
        Ok(())
    } else {
        Err(CliError::TauriCliMissing)
    }
}

/// Run `cargo tauri <platform> init` once, when `gen/` is absent.
///
/// # Errors
/// [`CliError::BuildFailed`] if the init exits non-zero, [`CliError::CommandSpawn`] if it cannot be
/// started.
#[instrument(skip(ui), fields(native_dir = %native_dir.display()))]
pub(crate) fn ensure_mobile_project(
    native_dir: &Path,
    app: &str,
    platform: &str,
    release: bool,
    ui: &Ui,
) -> CliResult<()> {
    let gen_dir = match platform {
        "ios" => native_dir.join("gen").join("apple"),
        _ => native_dir.join("gen").join("android"),
    };
    if gen_dir.exists() {
        return Ok(());
    }
    ui.section(format!("Initializing the {platform} project (gen/)"));
    ui.note("commit gen/ afterwards — signing config and plist/gradle edits live there");
    build_step(
        &format!("cargo tauri {platform} init"),
        Command::new("cargo")
            .args(["tauri", platform, "init"])
            .current_dir(native_dir),
    )
}

#[cfg(test)]
mod tests {
    use super::native_crate_name;

    #[test]
    fn native_crate_name_underscores_the_app() {
        assert_eq!(native_crate_name("main"), "main_native");
        assert_eq!(native_crate_name("point-of-sale"), "point_of_sale_native");
    }
}
