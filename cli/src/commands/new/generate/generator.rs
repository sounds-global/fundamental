//! The [`generate`] entry point that writes a scaffolded project to disk, and the files it writes.

use std::path::Path;

use tracing::{info, instrument, warn};

use super::ProjectPlan;
use super::app_templates::{app_cargo_toml, app_lib_rs, app_main_rs};
use super::generate_domain_crate::domain_crate_files;
use super::native_templates::{
    ICON_FILES, android_build_gradle, android_hooks_plugin_kt, android_manifest, hooks_build_rs,
    hooks_cargo_toml, hooks_lib_rs, ios_hooks_plugin_swift, ios_package_swift, native_build_rs,
    native_capabilities_json, native_cargo_toml, native_desktop_hooks_rs, native_lib_rs,
    native_main_rs, native_platform_hooks_rs, native_platforms_readme, native_tauri_conf_json,
};
use super::scaffold_files::ScaffoldFiles;
use super::templates::{
    clippy_toml, fun_toml, gitignore, nextest_toml, readme, tailwind_input_css, web_app_cargo_toml,
    web_build_rs, web_document_rs, web_lib_rs, web_live_boot_rs, web_page_index_rs,
    workspace_cargo_toml,
};

use super::islands_templates::{islands_cargo_toml, islands_lib_rs};
use crate::helpers::{WorkspaceManifest, git};
use crate::{CliError, CliResult};

/// Write `files`, the [`project_files`] of `plan`, never replacing one that exists, then make the
/// project a git repository unless it is inside one already. A missing or failing `git` is logged
/// and skipped: the project is usable without it.
///
/// # Errors
/// [`CliError::ScaffoldFilesExist`] if a file exists by the time it is written, and
/// [`CliError::FileIo`] if any directory or file cannot be written.
#[instrument(skip_all, fields(path = %plan.path.display()))]
pub(crate) fn generate(plan: &ProjectPlan, files: &ScaffoldFiles) -> CliResult<()> {
    files.write_new()?;
    init_git(&plan.path);
    Ok(())
}

/// Every file of the project `plan` describes, under its path: the workspace's own files, the
/// scaffolded domain crate and, with surfaces, the app crate.
#[must_use]
pub(crate) fn project_files(plan: &ProjectPlan) -> ScaffoldFiles {
    let root = plan.path.as_path();
    let mut files = ScaffoldFiles::default();

    files.text(root.join("fun.toml"), fun_toml(plan));
    files.text(WorkspaceManifest::path_in(root), workspace_cargo_toml(plan));
    files.text(root.join("clippy.toml"), clippy_toml());
    files.text(root.join(".gitignore"), gitignore());
    files.text(root.join(".config").join("nextest.toml"), nextest_toml());
    files.text(root.join("README.md"), readme(plan));

    domain_crate_files(plan, root, &mut files);

    if plan.has_app() {
        app_crate_files(plan, &root.join("apps").join(&plan.app_name), &mut files);
    }
    files
}

/// Write one app crate into `app_dir`, as `fun new` and `fun add app` both do.
///
/// # Errors
/// [`CliError::FileIo`] if either file cannot be written.
pub(crate) fn generate_app_crate(plan: &ProjectPlan, app_dir: &Path) -> CliResult<()> {
    let mut files = ScaffoldFiles::default();
    app_crate_files(plan, app_dir, &mut files);
    files.write()
}

/// Adds the files of one app crate in `app_dir` to `files`.
fn app_crate_files(plan: &ProjectPlan, app_dir: &Path, files: &mut ScaffoldFiles) {
    if plan.is_web_shaped() {
        web_app_crate_files(plan, app_dir, files);
    } else if plan.has_app() {
        files.text(app_dir.join("Cargo.toml"), app_cargo_toml(plan));
        files.text(app_dir.join("src").join("lib.rs"), app_lib_rs(plan));
        files.text(app_dir.join("src").join("main.rs"), app_main_rs(plan));
    }
}

/// Adds the files of the web app crate to `files`: server binary, wasm library, build script,
/// and `pages/`.
fn web_app_crate_files(plan: &ProjectPlan, app_dir: &Path, files: &mut ScaffoldFiles) {
    files.text(app_dir.join("Cargo.toml"), web_app_cargo_toml(plan));
    files.text(app_dir.join("build.rs"), web_build_rs(plan));
    // A native-only app crate is a library hosted by the sibling `native/` crate.
    if plan.web {
        files.text(app_dir.join("src").join("main.rs"), app_main_rs(plan));
    }
    files.text(app_dir.join("src").join("lib.rs"), web_lib_rs(plan));
    if plan.sync {
        files.text(
            app_dir.join("src").join("live_boot.rs"),
            web_live_boot_rs(plan),
        );
    }
    files.text(
        app_dir.join("pages").join("index.rs"),
        web_page_index_rs(plan.has_islands_crate()),
    );
    if plan.has_islands_crate() {
        let islands = app_dir.join("islands");
        files.text(
            islands.join("Cargo.toml"),
            islands_cargo_toml(&plan.app_crate_name, &plan.domains),
        );
        files.text(
            islands.join("src").join("lib.rs"),
            islands_lib_rs(&plan.app_name, &plan.app_crate_name, &plan.domains),
        );
    }
    if let Some(document) = web_document_rs(plan) {
        files.text(app_dir.join("pages").join("document.rs"), document);
    }
    if plan.tailwind {
        files.text(
            app_dir.join("styles").join("input.css"),
            tailwind_input_css(),
        );
    }
    if plan.native {
        native_crate_files(plan, &app_dir.join("native"), files);
    }
}

/// Write the native crate tree under `native_dir`: host crate, hooks plugin and `platforms/`.
///
/// # Errors
/// [`CliError::FileIo`] if any file cannot be written.
pub(crate) fn generate_native_crate(plan: &ProjectPlan, native_dir: &Path) -> CliResult<()> {
    let mut files = ScaffoldFiles::default();
    native_crate_files(plan, native_dir, &mut files);
    files.write()
}

/// Adds the files of the native crate tree under `native_dir` to `files`.
#[expect(clippy::too_many_lines, reason = "readability baseline")]
fn native_crate_files(plan: &ProjectPlan, native_dir: &Path, files: &mut ScaffoldFiles) {
    files.text(native_dir.join("Cargo.toml"), native_cargo_toml(plan));
    files.text(native_dir.join("build.rs"), native_build_rs());
    files.text(
        native_dir.join("tauri.conf.json"),
        native_tauri_conf_json(plan),
    );
    files.text(
        native_dir.join("capabilities").join("default.json"),
        native_capabilities_json(),
    );
    files.text(native_dir.join("src").join("lib.rs"), native_lib_rs(plan));
    files.text(native_dir.join("src").join("main.rs"), native_main_rs(plan));
    files.text(
        native_dir.join("src").join("platform_hooks.rs"),
        native_platform_hooks_rs(),
    );

    let icons = native_dir.join("icons");
    for (name, bytes) in ICON_FILES {
        files.bytes(icons.join(name), bytes);
    }

    let platforms = native_dir.join("platforms");
    files.text(platforms.join("README.md"), native_platforms_readme(plan));
    for os in ["macos", "windows", "linux"] {
        files.text(
            platforms.join(os).join("hooks.rs"),
            native_desktop_hooks_rs(os),
        );
    }
    files.text(
        platforms.join("ios").join("Package.swift"),
        ios_package_swift(plan),
    );
    files.text(
        platforms
            .join("ios")
            .join("Sources")
            .join("HooksPlugin.swift"),
        ios_hooks_plugin_swift(),
    );
    files.text(
        platforms.join("android").join("build.gradle.kts"),
        android_build_gradle(plan),
    );
    files.text(
        platforms
            .join("android")
            .join("src")
            .join("main")
            .join("AndroidManifest.xml"),
        android_manifest(),
    );
    files.text(
        platforms
            .join("android")
            .join("src")
            .join("main")
            .join("java")
            .join("HooksPlugin.kt"),
        android_hooks_plugin_kt(plan),
    );

    let hooks = native_dir.join("hooks");
    files.text(hooks.join("Cargo.toml"), hooks_cargo_toml(plan));
    files.text(hooks.join("build.rs"), hooks_build_rs());
    files.text(hooks.join("src").join("lib.rs"), hooks_lib_rs(plan));
}

/// Makes `root` a git repository unless it is inside a git work tree already, so an existing
/// repository, its `.git` and its history are left as they are and no repository is nested in
/// another. A missing or failing `git` is logged and skipped: the project is usable without it.
#[instrument(skip_all, fields(root = %root.display()))]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
fn init_git(root: &Path) {
    match git(root, &["rev-parse", "--is-inside-work-tree"]) {
        Ok(inside) if inside == "true" => {
            info!(
                path = %root.display(),
                "git init skipped: the project is inside a git work tree already"
            );
            return;
        }
        Ok(inside) => {
            info!(path = %root.display(), %inside, "the project is in a git directory, not a work tree; running git init");
        }
        Err(CliError::CommandFailed { code }) => {
            info!(path = %root.display(), code, "the project is in no git repository; running git init");
        }
        Err(error) => {
            warn!(path = %root.display(), %error, "git not available; skipping repository init");
            return;
        }
    }
    match git(root, &["init"]) {
        Ok(_) => info!(path = %root.display(), "git init ran: the project is a new git repository"),
        Err(error) => warn!(path = %root.display(), %error, "git init failed; skipping"),
    }
}
