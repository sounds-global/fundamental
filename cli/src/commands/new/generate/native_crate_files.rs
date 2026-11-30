//! [`native_crate_files`]: the files of the native crate tree a web app crate hosts.

use std::path::Path;

use super::ProjectPlan;
use super::native_templates::{
    ICON_FILES, android_build_gradle, android_hooks_plugin_kt, android_manifest, hooks_build_rs,
    hooks_cargo_toml, hooks_lib_rs, ios_hooks_plugin_swift, ios_package_swift, native_build_rs,
    native_capabilities_json, native_cargo_toml, native_desktop_hooks_rs, native_lib_rs,
    native_main_rs, native_platform_hooks_rs, native_platforms_readme, native_tauri_conf_json,
};
use super::scaffold_files::ScaffoldFiles;

/// Adds the files of the native crate tree under `native_dir` to `files`: host crate, hooks
/// plugin and `platforms/`.
#[expect(clippy::too_many_lines, reason = "readability baseline")]
pub(super) fn native_crate_files(plan: &ProjectPlan, native_dir: &Path, files: &mut ScaffoldFiles) {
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
