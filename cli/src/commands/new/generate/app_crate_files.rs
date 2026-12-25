//! [`app_crate_files`]: the files of one app crate, as `fun new` and `fun add app` write it.

use std::path::Path;

use super::ProjectPlan;
use super::app_templates::{app_cargo_toml, app_lib_rs, app_main_rs};
use super::islands_templates::{islands_cargo_toml, islands_lib_rs};
use super::native_crate_files::native_crate_files;
use super::scaffold_files::ScaffoldFiles;
use super::templates::{
    tailwind_input_css, web_app_cargo_toml, web_build_rs, web_document_rs, web_lib_rs,
    web_live_boot_rs, web_page_index_rs,
};
use crate::helpers::{CrateManifest, NamesFile};
use crate::typedb::TypedbApp;
use tracing::warn;

/// Adds the files of one app crate in `app_dir` to `files`.
pub(super) fn app_crate_files(plan: &ProjectPlan, app_dir: &Path, files: &mut ScaffoldFiles) {
    if plan.is_web_shaped() || plan.has_app() {
        // The stored names the app mounts: none yet, so the file is its header.
        files.text(app_dir.join(NamesFile::NAME), NamesFile::HEADER.to_owned());
    }
    let typedb = plan.typedb_app();
    let manifest_path = app_dir.join("Cargo.toml");
    let manifest = |rendered: String| match &typedb {
        Some(wiring) => with_typedb(wiring, &manifest_path, rendered),
        None => rendered,
    };
    if plan.is_web_shaped() {
        files.text(manifest_path.clone(), manifest(web_app_cargo_toml(plan)));
        web_app_crate_files(plan, app_dir, files);
    } else if plan.has_app() {
        files.text(manifest_path.clone(), manifest(app_cargo_toml(plan)));
        files.text(app_dir.join("src").join("lib.rs"), app_lib_rs(plan));
        files.text(app_dir.join("src").join("main.rs"), app_main_rs(plan));
    }
    for (path, source) in typedb.iter().flat_map(|wiring| wiring.files(app_dir)) {
        files.text(path, source);
    }
}

/// `rendered`, the app's `Cargo.toml` at `path` as its template writes it, with what the app's
/// TypeDB `wiring` needs: the features, `tokio` from the workspace, and a web app's targets. A
/// manifest that cannot be amended is kept as rendered, which is logged.
fn with_typedb(wiring: &TypedbApp, path: &Path, rendered: String) -> String {
    let amended = CrateManifest::parse(path, &rendered).and_then(|mut manifest| {
        wiring.amend(&mut manifest, true)?;
        Ok(manifest.text())
    });
    match amended {
        Ok(text) => text,
        Err(error) => {
            warn!(?error, path = %path.display(), "the app's manifest did not take its TypeDB wiring");
            rendered
        }
    }
}

/// Adds the files of the web app crate to `files`, but its manifest: server binary, wasm
/// library, build script, and `pages/`.
fn web_app_crate_files(plan: &ProjectPlan, app_dir: &Path, files: &mut ScaffoldFiles) {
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
