//! `fun add domain`, driven non-interactively through the binary against a temporary project.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;
use toml::Table;

mod common;
use common::{rewrite, single_domain_project};

/// `fun <args>` run in the project at `root`; piped, so it is unattended.
fn fun_in(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fun"))
        .args(args)
        .env("CARGO_NET_OFFLINE", "true")
        .current_dir(root)
        .output()
        .expect("spawn fun")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn toml_of(root: &Path, file: &str) -> Table {
    read(&root.join(file)).parse().expect("a manifest")
}

/// A new project `acme` with `extra` passed to `fun new`, its domain `shared`.
fn acme(extra: &[&str]) -> (TempDir, PathBuf) {
    let tmp = TempDir::new().expect("a temporary directory");
    let root = tmp.path().join("acme");
    let out = Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .args(["new", "acme"])
        .arg(&root)
        .args(["--domain", "shared"])
        .args(extra)
        .output()
        .expect("spawn fun");
    assert!(out.status.success(), "`fun new` failed: {out:?}");
    (tmp, root)
}

/// The worker project `acme`, its app `main` beside the domain `shared`.
fn worker_acme() -> (TempDir, PathBuf) {
    acme(&["--surfaces", "worker"])
}

/// `fun add domain <args>` in `root`, which must succeed.
fn add_domain(root: &Path, args: &[&str]) -> String {
    let mut all = vec!["add", "domain"];
    all.extend(args);
    let out = fun_in(root, &all);
    assert!(
        out.status.success(),
        "`fun add domain` failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn an_added_domain_is_a_crate_at_its_own_directory_named_by_its_package() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing"]);

    let package = toml_of(&root, "domain/billing/Cargo.toml");
    assert_eq!(
        package["package"]["name"].as_str(),
        Some("domain_billing"),
        "{package}"
    );
    assert!(root.join("domain/billing/src/lib.rs").is_file());
}

/// `fun add domain <args>` in `root`, which must fail; its stderr.
fn refused(root: &Path, args: &[&str]) -> String {
    let mut all = vec!["add", "domain"];
    all.extend(args);
    let out = fun_in(root, &all);
    assert!(!out.status.success(), "`fun add domain` succeeded: {out:?}");
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Every file under `dir`, by its path relative to `dir`, with its text.
fn tree(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(&next).expect("a directory").flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let text = read(&path);
                files.push((path.strip_prefix(dir).expect("below").to_path_buf(), text));
            }
        }
    }
    files.sort();
    files
}

#[test]
fn an_added_domain_is_a_workspace_member() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing"]);

    let workspace = toml_of(&root, "Cargo.toml");
    let members = workspace["workspace"]["members"]
        .as_array()
        .expect("a members array");
    assert!(
        members.iter().any(|m| m.as_str() == Some("domain/billing")),
        "{members:?}"
    );
}

#[test]
fn an_added_domain_is_a_workspace_dependency_by_its_path() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing"]);

    let workspace = toml_of(&root, "Cargo.toml");
    assert_eq!(
        workspace["workspace"]["dependencies"]["domain_billing"]["path"].as_str(),
        Some("domain/billing"),
        "{workspace}"
    );
}

#[test]
fn an_added_domain_is_declared_right_after_the_domain_before_it() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing"]);

    let text = read(&root.join("Cargo.toml"));
    assert!(
        text.contains(
            "domain_shared = { path = \"domain/shared\" }\ndomain_billing = { path = \"domain/billing\" }\n"
        ),
        "{text}"
    );
}

#[test]
fn an_added_domain_is_the_crate_fun_new_writes_for_the_same_choice() {
    let tmp = TempDir::new().expect("a temporary directory");
    let created = tmp.path().join("acme");
    let out = Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .args(["new", "acme"])
        .arg(&created)
        .args(["--domain", "billing", "--with", "models,actions,slices"])
        .output()
        .expect("spawn fun");
    assert!(out.status.success(), "`fun new` failed: {out:?}");

    let (_added_tmp, root) = acme(&[]);
    add_domain(&root, &["billing", "--with", "models,actions,slices"]);

    assert_eq!(
        tree(&root.join("domain/billing")),
        tree(&created.join("domain/billing"))
    );
}

#[test]
fn an_added_domain_an_app_asks_for_server_is_the_crate_fun_new_writes_for_that_app() {
    let tmp = TempDir::new().expect("a temporary directory");
    let created = tmp.path().join("acme");
    let out = Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .args(["new", "acme"])
        .arg(&created)
        .args(["--surfaces", "api", "--domain", "billing"])
        .args(["--with", "models,actions"])
        .output()
        .expect("spawn fun");
    assert!(out.status.success(), "`fun new` failed: {out:?}");

    let (_added_tmp, root) = acme(&["--surfaces", "api"]);
    add_domain(
        &root,
        &["billing", "--with", "models,actions", "--app", "main"],
    );

    assert_eq!(
        tree(&root.join("domain/billing")),
        tree(&created.join("domain/billing"))
    );
}

#[test]
fn an_added_domain_with_messages_holds_its_messages_directory_build_script_and_module() {
    let (_tmp, root) = acme(&[]);
    add_domain(&root, &["billing", "--with", "messages"]);

    assert!(
        root.join("domain/billing/locales/en/messages.mf2")
            .is_file()
    );
    assert!(
        read(&root.join("domain/billing/build.rs"))
            .contains("fundamental_messages_build::generate();")
    );
    let lib = read(&root.join("domain/billing/src/lib.rs"));
    assert!(lib.contains("fundamental::messages::messages!();"), "{lib}");
}

#[test]
fn an_added_domain_with_projections_holds_the_gated_module_and_its_features() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing", "--with", "projections"]);

    assert!(root.join("domain/billing/src/projections/mod.rs").is_file());
    let lib = read(&root.join("domain/billing/src/lib.rs"));
    assert!(
        lib.contains("#[cfg(feature = \"sync-server\")]\npub mod projections;\n"),
        "{lib}"
    );
    let package = toml_of(&root, "domain/billing/Cargo.toml");
    let features = package["features"].as_table().expect("a features table");
    for name in ["sync", "device", "sync-server"] {
        assert!(features.contains_key(name), "missing {name}: {features:?}");
    }
}

#[test]
fn an_added_domain_with_events_holds_the_gated_module_and_its_feature() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing", "--with", "events"]);

    assert!(root.join("domain/billing/src/events/mod.rs").is_file());
    let lib = read(&root.join("domain/billing/src/lib.rs"));
    assert!(
        lib.contains("#[cfg(feature = \"events\")]\npub mod events;\n"),
        "{lib}"
    );
    let manifest = read(&root.join("domain/billing/Cargo.toml"));
    assert!(
        manifest.contains("events = [\"fundamental/nats\"]"),
        "{manifest}"
    );
}

#[test]
fn an_added_domain_with_events_is_the_crate_fun_new_writes_for_the_same_choice() {
    let tmp = TempDir::new().expect("a temporary directory");
    let created = tmp.path().join("acme");
    let out = Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .args(["new", "acme"])
        .arg(&created)
        .args(["--domain", "billing", "--with", "events"])
        .output()
        .expect("spawn fun");
    assert!(out.status.success(), "`fun new` failed: {out:?}");

    let (_added_tmp, root) = acme(&[]);
    add_domain(&root, &["billing", "--with", "events"]);

    assert_eq!(
        tree(&root.join("domain/billing")),
        tree(&created.join("domain/billing"))
    );
}

#[test]
fn an_added_domain_holds_only_what_with_chose() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing", "--with", "models"]);

    let lib = read(&root.join("domain/billing/src/lib.rs"));
    assert!(lib.contains("pub mod models;"), "{lib}");
    assert!(!root.join("domain/billing/src/actions").exists());
    assert!(!root.join("domain/billing/src/slices").exists());
}

#[test]
fn an_added_domain_made_unattended_without_with_is_a_bare_crate() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing"]);

    let package = toml_of(&root, "domain/billing/Cargo.toml");
    assert!(!package.contains_key("dependencies"), "{package}");
    assert!(!package.contains_key("features"), "{package}");
    assert_eq!(
        fs::read_dir(root.join("domain/billing/src"))
            .expect("its src")
            .count(),
        1,
        "only lib.rs"
    );
}

#[test]
fn an_unknown_with_name_is_refused_and_writes_nothing() {
    let (_tmp, root) = worker_acme();
    let before = read(&root.join("Cargo.toml"));
    let stderr = refused(&root, &["billing", "--with", "modles"]);

    assert!(stderr.contains("error[CLI_090]"), "{stderr}");
    assert!(!root.join("domain/billing").exists());
    assert_eq!(read(&root.join("Cargo.toml")), before);
}

#[test]
fn an_added_domain_used_by_no_app_is_in_no_app_unattended() {
    let (_tmp, root) = worker_acme();
    let before = read(&root.join("apps/main/Cargo.toml"));
    add_domain(&root, &["billing"]);

    assert_eq!(read(&root.join("apps/main/Cargo.toml")), before);
}

#[test]
fn an_app_named_with_app_depends_on_the_domain_as_on_its_other_domain() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing", "--with", "events", "--app", "main"]);

    let app = read(&root.join("apps/main/Cargo.toml"));
    assert!(
        app.contains("domain_billing = { workspace = true, features = [\"server\", \"events\"] }"),
        "{app}"
    );
}

#[test]
fn a_worker_app_does_not_ask_a_domain_without_events_for_them() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing", "--with", "actions", "--app", "main"]);

    let app = read(&root.join("apps/main/Cargo.toml"));
    assert!(
        app.contains("domain_billing = { workspace = true, features = [\"server\"] }"),
        "{app}"
    );
}

#[test]
fn a_domain_added_to_a_worker_app_without_events_declares_no_events_feature() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing", "--with", "actions", "--app", "main"]);

    let manifest = read(&root.join("domain/billing/Cargo.toml"));
    assert!(!manifest.contains("events ="), "{manifest}");
    assert!(!manifest.contains("fundamental/nats"), "{manifest}");
}

#[test]
fn a_domain_with_events_added_to_a_worker_app_declares_the_events_feature() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing", "--with", "events", "--app", "main"]);

    let manifest = read(&root.join("domain/billing/Cargo.toml"));
    assert!(
        manifest.contains("events = [\"fundamental/nats\"]"),
        "{manifest}"
    );
}

#[test]
fn the_feature_an_app_asks_of_the_domain_is_added_to_it_and_reported() {
    let (_tmp, root) = worker_acme();
    let out = add_domain(&root, &["billing", "--app", "main"]);

    let package = toml_of(&root, "domain/billing/Cargo.toml");
    assert_eq!(
        package["features"]["server"].as_array().map(Vec::len),
        Some(1),
        "{package}"
    );
    assert!(
        out.contains("added the `server` feature to domain_billing"),
        "{out}"
    );
}

/// The project `acme` with the worker app `main` and the web app `web`.
fn worker_and_web_acme() -> (TempDir, PathBuf) {
    let (tmp, root) = worker_acme();
    let out = fun_in(&root, &["add", "app", "web", "--surfaces", "web", "--yes"]);
    assert!(out.status.success(), "`fun add app` failed: {out:?}");
    (tmp, root)
}

#[test]
fn each_app_named_with_app_depends_on_the_domain() {
    let (_tmp, root) = worker_and_web_acme();
    add_domain(&root, &["billing", "--app", "main,web"]);

    for app in ["main", "web"] {
        let manifest = toml_of(&root, &format!("apps/{app}/Cargo.toml"));
        assert_eq!(
            manifest["dependencies"]["domain_billing"]["workspace"].as_bool(),
            Some(true),
            "{app}: {manifest}"
        );
    }
}

#[test]
fn a_web_app_asks_the_domain_for_its_server_build_where_it_asks_its_other_domain() {
    let (_tmp, root) = worker_and_web_acme();
    add_domain(&root, &["billing", "--app", "web"]);

    let web = read(&root.join("apps/web/Cargo.toml"));
    assert!(
        web.contains("\"domain_shared/server\", \"domain_billing/server\""),
        "{web}"
    );
    assert!(
        web.contains("domain_billing = { workspace = true }"),
        "{web}"
    );
}

#[test]
fn an_app_named_with_app_that_does_not_exist_is_refused_and_writes_nothing() {
    let (_tmp, root) = worker_acme();
    let before = read(&root.join("Cargo.toml"));
    let stderr = refused(&root, &["billing", "--app", "main,nope"]);

    assert!(
        stderr.contains("error[CLI_009]") && stderr.contains("nope"),
        "{stderr}"
    );
    assert!(!root.join("domain/billing").exists());
    assert_eq!(read(&root.join("Cargo.toml")), before);
}

#[test]
fn a_domain_named_with_on_is_a_dependency_of_the_new_one() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["billing", "--on", "shared"]);

    let package = toml_of(&root, "domain/billing/Cargo.toml");
    assert_eq!(
        package["dependencies"]["domain_shared"]["workspace"].as_bool(),
        Some(true),
        "{package}"
    );
}

#[test]
fn a_domain_named_with_on_that_does_not_exist_is_refused_and_writes_nothing() {
    let (_tmp, root) = worker_acme();
    let before = read(&root.join("Cargo.toml"));
    let stderr = refused(&root, &["billing", "--on", "nope"]);

    assert!(
        stderr.contains("error[CLI_087]") && stderr.contains("nope"),
        "{stderr}"
    );
    assert!(!root.join("domain/billing").exists());
    assert_eq!(read(&root.join("Cargo.toml")), before);
}

#[test]
fn a_domain_named_with_on_that_the_workspace_does_not_declare_is_refused_and_writes_nothing() {
    let (_tmp, root) = worker_acme();
    add_domain(&root, &["ledger"]);
    rewrite(&root.join("Cargo.toml"), |text| {
        text.replacen("domain_ledger = { path = \"domain/ledger\" }\n", "", 1)
    });
    let before = read(&root.join("Cargo.toml"));
    let stderr = refused(&root, &["billing", "--on", "ledger"]);

    assert!(
        stderr.contains("error[CLI_089]") && stderr.contains("domain_ledger"),
        "{stderr}"
    );
    assert!(!root.join("domain/billing").exists());
    assert_eq!(read(&root.join("Cargo.toml")), before);
}

#[test]
fn a_domain_that_exists_is_refused() {
    let (_tmp, root) = worker_acme();
    let stderr = refused(&root, &["shared"]);

    assert!(
        stderr.contains("error[CLI_092]") && stderr.contains("domain/shared/"),
        "{stderr}"
    );
}

#[test]
fn a_domain_that_exists_is_left_as_it_was() {
    let (_tmp, root) = worker_acme();
    let crate_before = tree(&root.join("domain/shared"));
    let workspace_before = read(&root.join("Cargo.toml"));
    refused(&root, &["shared", "--with", "models"]);

    assert_eq!(tree(&root.join("domain/shared")), crate_before);
    assert_eq!(read(&root.join("Cargo.toml")), workspace_before);
}

#[test]
fn a_domain_the_workspace_already_declares_is_refused() {
    let (_tmp, root) = worker_acme();
    let workspace = root.join("Cargo.toml");
    let text = read(&workspace).replace(
        "[workspace.dependencies]\n",
        "[workspace.dependencies]\ndomain_billing = { path = \"elsewhere\" }\n",
    );
    fs::write(&workspace, text).expect("declare billing");
    let stderr = refused(&root, &["billing"]);

    assert!(
        stderr.contains("error[CLI_092]") && stderr.contains("declares `domain_billing`"),
        "{stderr}"
    );
    assert!(!root.join("domain/billing").exists());
}

#[test]
fn an_invalid_domain_name_is_refused() {
    let (_tmp, root) = worker_acme();
    let stderr = refused(&root, &["1bad"]);

    assert!(stderr.contains("CLI_086"), "{stderr}");
    assert!(!root.join("domain/1bad").exists());
}

#[test]
fn a_single_layout_project_is_refused_with_the_manual_move() {
    let (_tmp, root) = single_domain_project();
    let stderr = refused(&root, &["billing"]);

    assert!(stderr.contains("error[CLI_093]"), "{stderr}");
    assert!(
        stderr.contains("move `domain/` to `domain/<name>/`")
            && stderr.contains("[workspace.dependencies]"),
        "{stderr}"
    );
}

#[test]
fn a_single_layout_project_is_left_as_it_was() {
    let (_tmp, root) = single_domain_project();
    let workspace_before = read(&root.join("Cargo.toml"));
    refused(&root, &["billing"]);

    assert!(!root.join("domain/billing").exists());
    assert_eq!(read(&root.join("Cargo.toml")), workspace_before);
}

#[test]
fn there_is_no_database_option() {
    let (_tmp, root) = worker_acme();
    let stderr = refused(&root, &["billing", "--db", "sql"]);

    assert!(stderr.contains("unexpected argument '--db'"), "{stderr}");
    assert!(!root.join("domain/billing").exists());
}
