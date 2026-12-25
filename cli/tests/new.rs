//! `fun new`, driven non-interactively through the binary; the build tests compile what it writes.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;
use toml::Table;

mod common;
use common::{cargo_in_generated, fun_in, manifest_text, rewrite, single_domain_project};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("cli is nested under the repo root")
        .to_path_buf()
}

fn run_new(name: &str, path: &Path, extra: &[&str]) {
    let status = Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .arg("new")
        .arg(name)
        .arg(path)
        .args(extra)
        .status()
        .expect("spawn fun");
    assert!(status.success(), "`fun new` exited non-zero: {status:?}");
}

/// Piped, so `console` emits plain text without ANSI styling.
fn run_new_capture(name: &str, path: &Path, extra: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .arg("new")
        .arg(name)
        .arg(path)
        .args(extra)
        .output()
        .expect("spawn fun");
    assert!(out.status.success(), "`fun new` exited non-zero: {out:?}");
    String::from_utf8(out.stdout).expect("stdout is utf-8")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn domain_only_emits_a_library_workspace_and_no_app() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    run_new("acme", &root, &["--yes"]);

    for f in [
        "fun.toml",
        "Cargo.toml",
        ".gitignore",
        "README.md",
        "domain/acme/Cargo.toml",
        "domain/acme/src/lib.rs",
    ] {
        assert!(root.join(f).exists(), "missing {f}");
    }
    assert!(
        !root.join("domain/Cargo.toml").exists(),
        "no crate directly at domain/"
    );

    assert!(
        !root.join("apps").exists(),
        "domain-only must not emit apps/"
    );

    let toml = manifest_text(&root);
    assert!(
        !toml.contains("[apps"),
        "domain-only must have no [apps]: {toml}"
    );
    assert!(toml.contains("name = \"acme\""));

    let workspace = read(&root.join("Cargo.toml"));
    assert!(
        workspace.contains("members = [\"domain/acme\"]"),
        "{workspace}"
    );

    let domain_toml = read(&root.join("domain/acme/Cargo.toml"));
    assert!(
        domain_toml.contains("name = \"domain_acme\""),
        "{domain_toml}"
    );
    assert!(domain_toml.contains("edition = \"2024\""));
}

/// The root of a new domain-only project `acme`.
fn domain_only_acme() -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    run_new("acme", &root, &["--yes"]);
    (tmp, root)
}

#[test]
fn a_new_domain_has_no_sync_module() {
    let (_tmp, root) = domain_only_acme();

    assert!(!root.join("domain/acme/src/sync").exists());
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(!lib.contains("mod sync"), "{lib}");
}

/// The root of a new domain-only project `acme` whose domain holds `with`.
fn acme_with(with: &str) -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    run_new("acme", &root, &["--yes", "--with", with]);
    (tmp, root)
}

#[test]
fn a_new_domain_gates_its_slices_module_on_the_sync_feature() {
    let (_tmp, root) = acme_with("slices");

    assert!(root.join("domain/acme/src/slices/mod.rs").is_file());
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(
        lib.contains("#[cfg(feature = \"sync\")]\npub mod slices;\n"),
        "{lib}"
    );
}

#[test]
fn a_new_domain_has_no_projections_module_while_none_is_chosen() {
    let (_tmp, root) = acme_with("models,actions,slices");

    assert!(!root.join("domain/acme/src/projections").exists());
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(!lib.contains("projections"), "{lib}");
}

#[test]
fn with_projections_gates_the_projections_module_on_the_sync_server_feature() {
    let (_tmp, root) = acme_with("projections");

    assert!(root.join("domain/acme/src/projections/mod.rs").is_file());
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(
        lib.contains("#[cfg(feature = \"sync-server\")]\npub mod projections;\n"),
        "{lib}"
    );
}

#[test]
fn with_projections_declares_the_sync_features_and_the_server_side_one() {
    let (_tmp, root) = acme_with("projections");

    let features = features_of(&root, "domain/acme/Cargo.toml");
    for name in ["sync", "device", "sync-server"] {
        assert!(features.contains_key(name), "missing {name}: {features:?}");
    }
}

#[test]
fn with_authz_gates_the_authz_module_on_the_authz_feature() {
    let (_tmp, root) = acme_with("authz");

    assert!(root.join("domain/acme/src/authz/mod.rs").is_file());
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(
        lib.contains("#[cfg(feature = \"authz\")]\npub mod authz;\n"),
        "{lib}"
    );
}

#[test]
fn with_authz_declares_the_feature_that_forwards_the_authorization_schema() {
    let (_tmp, root) = acme_with("authz");

    let features = features_of(&root, "domain/acme/Cargo.toml");
    assert_eq!(
        features["authz"],
        toml::Value::Array(vec![toml::Value::String(
            "fundamental/authz-schema".to_owned()
        )]),
        "{features:?}"
    );
}

#[test]
fn a_new_domain_has_no_authz_module_while_none_is_chosen() {
    let (_tmp, root) = acme_with("models,actions,slices,projections,events");

    assert!(!root.join("domain/acme/src/authz").exists());
    let features = features_of(&root, "domain/acme/Cargo.toml");
    assert!(!features.contains_key("authz"), "{features:?}");
}

#[test]
fn with_messages_writes_the_source_language_file_with_no_message_yet() {
    let (_tmp, root) = acme_with("messages");

    assert_eq!(
        read(&root.join("domain/acme/locales/en/messages.mf2")),
        "@locale en\n---\n"
    );
}

#[test]
fn with_messages_writes_the_build_script_that_builds_them() {
    let (_tmp, root) = acme_with("messages");

    let build = read(&root.join("domain/acme/build.rs"));
    assert!(
        build.contains("fn main() {\n    fundamental_messages_build::generate();\n}"),
        "{build}"
    );
}

#[test]
fn with_messages_declares_the_messages_module_in_the_crate_root() {
    let (_tmp, root) = acme_with("messages");

    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(
        lib.contains("\nfundamental::messages::messages!();\n"),
        "{lib}"
    );
}

#[test]
fn with_messages_takes_fundamental_with_messages_and_the_build_script_s_dependency() {
    let (_tmp, root) = acme_with("models,messages");

    let manifest: toml::Table = read(&root.join("domain/acme/Cargo.toml")).parse().unwrap();
    assert_eq!(
        manifest["dependencies"]["fundamental"]["features"],
        toml::Value::Array(vec![toml::Value::String("messages".to_owned())]),
        "{manifest:?}"
    );
    assert!(
        manifest["build-dependencies"]
            .get("fundamental_messages_build")
            .is_some(),
        "{manifest:?}"
    );
}

#[test]
fn with_messages_declares_no_cargo_feature() {
    let (_tmp, root) = acme_with("messages");

    let manifest: toml::Table = read(&root.join("domain/acme/Cargo.toml")).parse().unwrap();
    assert!(!manifest.contains_key("features"), "{manifest:?}");
}

#[test]
fn a_new_domain_has_no_messages_while_none_are_chosen() {
    let (_tmp, root) = acme_with("models,actions,slices,projections,events,authz");

    assert!(!root.join("domain/acme/locales").exists());
    assert!(!root.join("domain/acme/build.rs").exists());
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(!lib.contains("messages!"), "{lib}");
}

#[test]
fn with_projections_writes_no_slices_module() {
    let (_tmp, root) = acme_with("projections");

    assert!(!root.join("domain/acme/src/slices").exists());
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(!lib.contains("slices"), "{lib}");
}

#[test]
fn a_new_domain_with_slices_keeps_its_sync_feature_names() {
    let (_tmp, root) = acme_with("slices");

    let features = features_of(&root, "domain/acme/Cargo.toml");
    for name in ["sync", "device", "sync-server"] {
        assert!(features.contains_key(name), "missing {name}: {features:?}");
    }
}

#[test]
fn with_models_writes_the_models_module() {
    let (_tmp, root) = acme_with("models");

    assert!(root.join("domain/acme/src/models/mod.rs").is_file());
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(lib.contains("\npub mod models;\n"), "{lib}");
}

#[test]
fn with_models_writes_no_actions_or_slices_module() {
    let (_tmp, root) = acme_with("models");

    let src = root.join("domain/acme/src");
    assert!(!src.join("actions").exists());
    assert!(!src.join("slices").exists());
    let lib = read(&src.join("lib.rs"));
    assert!(!lib.contains("actions") && !lib.contains("slices"), "{lib}");
}

#[test]
fn with_models_takes_no_dependency_of_actions() {
    let (_tmp, root) = acme_with("models");

    let manifest = read(&root.join("domain/acme/Cargo.toml"));
    assert!(!manifest.contains("[target."), "{manifest}");
    assert!(!manifest.contains("\"server\""), "{manifest}");
}

#[test]
fn with_models_declares_no_feature_of_slices() {
    let (_tmp, root) = acme_with("models");

    assert!(features_of(&root, "domain/acme/Cargo.toml").is_empty());
}

#[test]
fn with_models_depends_on_the_framework_and_serde_through_the_workspace() {
    let (_tmp, root) = acme_with("models");

    let dependencies = dependencies_of(&root, "domain/acme/Cargo.toml");
    for name in ["fundamental", "serde"] {
        assert_eq!(
            dependencies[name].get("workspace"),
            Some(&toml::Value::Boolean(true)),
            "{name}: {dependencies:?}"
        );
    }
}

#[test]
fn with_actions_builds_the_framework_server_off_wasm() {
    let (_tmp, root) = acme_with("actions");

    let manifest: Table = read(&root.join("domain/acme/Cargo.toml")).parse().unwrap();
    let off_wasm = &manifest["target"]["cfg(not(target_arch = \"wasm32\"))"]["dependencies"];
    assert_eq!(
        off_wasm["fundamental"]["features"],
        toml::Value::from(vec!["server"])
    );
}

#[test]
fn with_actions_writes_the_actions_module() {
    let (_tmp, root) = acme_with("actions");

    assert!(root.join("domain/acme/src/actions/mod.rs").is_file());
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(lib.contains("\npub mod actions;\n"), "{lib}");
}

/// The domain crate of a new domain-only project `acme` made with `extra`.
fn bare_acme(extra: &[&str]) -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    let mut args = vec!["--yes"];
    args.extend(extra);
    run_new("acme", &root, &args);
    (tmp, root)
}

#[test]
fn a_domain_made_unattended_without_with_is_a_bare_crate() {
    let (_tmp, root) = bare_acme(&[]);

    assert_bare(&root);
}

#[test]
fn a_domain_made_with_none_is_a_bare_crate() {
    let (_tmp, root) = bare_acme(&["--with", "none"]);

    assert_bare(&root);
}

/// The domain `acme` under `root` is a library crate holding no module, dependency or feature.
fn assert_bare(root: &Path) {
    let domain = root.join("domain/acme");
    let entries: Vec<_> = fs::read_dir(domain.join("src"))
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(entries, ["lib.rs"]);
    let lib = read(&domain.join("src/lib.rs"));
    assert!(!lib.contains("mod "), "{lib}");
    let manifest: Table = read(&domain.join("Cargo.toml")).parse().unwrap();
    let tables: Vec<&str> = manifest.keys().map(String::as_str).collect();
    assert_eq!(tables, ["lints", "package"], "{manifest:?}");
}

/// What a refused `fun new acme --with <with> --yes` printed on stderr, and the project root.
fn refused_with(with: &str) -> (TempDir, PathBuf, Output) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    let out = Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .args(["new", "acme"])
        .arg(&root)
        .args(["--yes", "--with", with])
        .output()
        .expect("spawn fun");
    (tmp, root, out)
}

#[test]
fn an_unknown_with_name_fails_the_run() {
    let (_tmp, _root, out) = refused_with("models,views");
    assert!(!out.status.success());
}

#[test]
fn an_unknown_with_name_is_refused_with_the_valid_names() {
    let (_tmp, _root, out) = refused_with("models,views");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(
            "error[CLI_090]: unknown domain content 'views'; expected none, models, actions, slices, projections"
        ),
        "{stderr}"
    );
}

#[test]
fn an_unknown_with_name_scaffolds_nothing() {
    let (_tmp, root, _out) = refused_with("views");
    assert!(!root.exists());
}

#[test]
fn fun_new_reviews_what_the_domain_holds() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    let out = run_new_capture("acme", &root, &["--yes", "--with", "slices,models"]);
    assert!(out.contains("holds     models, slices"), "{out}");
}

/// The parsed `file` of a new project `acme` with a worker app.
fn acme_manifest(file: &str) -> Table {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    run_new("acme", &root, &["--surfaces", "worker"]);
    read(&root.join(file)).parse().unwrap()
}

#[test]
fn the_workspace_declares_the_domain_as_a_dependency_by_its_path() {
    let workspace = acme_manifest("Cargo.toml");
    assert_eq!(
        workspace["workspace"]["dependencies"]["domain_acme"]["path"].as_str(),
        Some("domain/acme")
    );
}

#[test]
fn the_workspace_lists_the_domain_crate_as_a_member() {
    let workspace = acme_manifest("Cargo.toml");
    let members = workspace["workspace"]["members"].as_array().unwrap();
    assert!(
        members.iter().any(|m| m.as_str() == Some("domain/acme")),
        "{members:?}"
    );
}

#[test]
fn the_app_depends_on_the_domain_by_name_through_the_workspace() {
    let app = acme_manifest("apps/main/Cargo.toml");
    assert_eq!(
        app["dependencies"]["domain_acme"]["workspace"].as_bool(),
        Some(true)
    );
}

#[test]
fn the_app_no_longer_names_the_fixed_domain_alias() {
    let app = acme_manifest("apps/main/Cargo.toml");
    let dependencies = app["dependencies"].as_table().unwrap();
    assert!(!dependencies.contains_key("domain"), "{dependencies:?}");
}

/// `fun new my-app --yes`.
fn hyphenated_project() -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("my-app");
    run_new("my-app", &root, &["--yes"]);
    (tmp, root)
}

#[test]
fn a_hyphenated_project_names_its_domain_package_with_underscores() {
    let (_tmp, root) = hyphenated_project();

    let domain_toml = read(&root.join("domain/my_app/Cargo.toml"));
    assert!(
        domain_toml.contains("name = \"domain_my_app\""),
        "{domain_toml}"
    );
}

#[test]
fn a_hyphenated_project_has_no_domain_directory_spelled_with_hyphens() {
    let (_tmp, root) = hyphenated_project();

    assert!(!root.join("domain/my-app").exists());
}

#[test]
fn a_hyphenated_project_keeps_its_own_name_as_given() {
    let (_tmp, root) = hyphenated_project();

    assert!(manifest_text(&root).contains("name = \"my-app\""));
}

/// `fun new acme --surfaces <surfaces> --domain shop`, with what it printed.
fn shop_project(surfaces: &str) -> (TempDir, PathBuf, String) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    let stdout = run_new_capture("acme", &root, &["--surfaces", surfaces, "--domain", "shop"]);
    (tmp, root, stdout)
}

#[test]
fn the_domain_flag_names_the_domain_crate() {
    let (_tmp, root, _stdout) = shop_project("worker");

    let domain_toml = read(&root.join("domain/shop/Cargo.toml"));
    assert!(
        domain_toml.contains("name = \"domain_shop\""),
        "{domain_toml}"
    );
}

#[test]
fn the_domain_flag_leaves_no_domain_named_after_the_project() {
    let (_tmp, root, _stdout) = shop_project("worker");

    assert!(!root.join("domain/acme").exists());
}

#[test]
fn the_app_depends_on_the_domain_the_flag_names() {
    let (_tmp, root, _stdout) = shop_project("worker");

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(
        app_toml
            .contains("domain_shop = { workspace = true, features = [\"server\", \"events\"] }"),
        "{app_toml}"
    );
}

#[test]
fn the_workspace_declares_the_domain_the_flag_names() {
    let (_tmp, root, _stdout) = shop_project("worker");

    let workspace = read(&root.join("Cargo.toml"));
    assert!(
        workspace.contains("domain_shop = { path = \"domain/shop\" }"),
        "{workspace}"
    );
}

#[test]
fn fun_new_prints_the_domain_by_its_path() {
    let (_tmp, _root, stdout) = shop_project("worker");

    assert!(stdout.contains("domain/shop"), "{stdout}");
}

#[test]
fn fun_new_prints_the_domain_by_its_package() {
    let (_tmp, _root, stdout) = shop_project("worker");

    assert!(stdout.contains("domain_shop"), "{stdout}");
}

/// `fun new acme --yes --domain 1bad`: where it would have scaffolded, and how it ended.
fn refused_domain_run() -> (TempDir, PathBuf, Output) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    let out = Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .arg("new")
        .arg("acme")
        .arg(&root)
        .args(["--yes", "--domain", "1bad"])
        .output()
        .expect("spawn fun");
    (tmp, root, out)
}

/// What `fun new acme --yes --domain 1bad` printed to stderr.
fn refused_domain_stderr() -> String {
    let (_tmp, _root, out) = refused_domain_run();
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn an_invalid_domain_name_fails_the_run() {
    let (_tmp, _root, out) = refused_domain_run();
    assert!(!out.status.success(), "an invalid --domain must fail");
}

#[test]
fn an_invalid_domain_name_is_a_validation_failure() {
    let stderr = refused_domain_stderr();
    assert!(stderr.contains("CLI_004"), "{stderr}");
}

#[test]
fn an_invalid_domain_name_is_reported_as_one() {
    let stderr = refused_domain_stderr();
    assert!(stderr.contains("Invalid domain name"), "{stderr}");
}

#[test]
fn an_invalid_domain_name_is_refused_by_the_rules_of_a_project_name() {
    let stderr = refused_domain_stderr();
    assert!(
        stderr.contains("name must start with a letter or underscore"),
        "{stderr}"
    );
}

#[test]
fn an_invalid_domain_name_scaffolds_nothing() {
    let (_tmp, root, _out) = refused_domain_run();
    assert!(!root.exists(), "a refused run must not scaffold anything");
}

#[test]
fn generated_comments_name_the_domain_by_its_package() {
    let (_tmp, root, _stdout) = shop_project("web,api");

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains(
            "//     use domain_shop::CreateThing;\n\
             //     fundamental::mount_actions! { CreateThing }\n"
        ),
        "{lib}"
    );
}

#[test]
fn generated_comments_never_name_the_fixed_domain_alias() {
    let (_tmp, root, _stdout) = shop_project("web,api");

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(!lib.contains("`domain::"), "{lib}");
}

#[test]
fn a_web_app_depends_on_the_domain_through_the_workspace_without_features() {
    let (_tmp, root, _stdout) = shop_project("web,api");

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(
        app_toml.contains("domain_shop = { workspace = true }"),
        "{app_toml}"
    );
}

#[test]
fn a_web_apps_features_name_the_domain_by_its_package() {
    let (_tmp, root, _stdout) = shop_project("web,api");

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(app_toml.contains("\"domain_shop/server\""), "{app_toml}");
}

#[test]
fn a_web_apps_features_never_name_the_fixed_domain_alias() {
    let (_tmp, root, _stdout) = shop_project("web,api");

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(!app_toml.contains("\"domain/"), "{app_toml}");
}

#[test]
fn the_islands_crate_depends_on_the_domain_by_its_package() {
    let (_tmp, root, _stdout) = shop_project("web,api");

    let islands_toml = read(&root.join("apps/main/islands/Cargo.toml"));
    assert!(
        islands_toml.contains("domain_shop = { workspace = true }"),
        "{islands_toml}"
    );
}

#[test]
fn the_islands_entry_links_the_domain_by_its_package() {
    let (_tmp, root, _stdout) = shop_project("web,api");

    let islands = read(&root.join("apps/main/islands/src/lib.rs"));
    assert!(islands.contains("use domain_shop as _;"), "{islands}");
}

#[test]
fn the_readme_names_the_domain_by_its_path() {
    let (_tmp, root, _stdout) = shop_project("web,api");

    let readme = read(&root.join("README.md"));
    assert!(readme.contains("`domain/shop/`"), "{readme}");
}

#[test]
fn new_scaffolds_parallel_tests_and_optimised_test_dependencies() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    run_new("acme", &root, &["--yes"]);

    let nextest: Table = read(&root.join(".config/nextest.toml")).parse().unwrap();
    assert_eq!(
        nextest["profile"]["default"]["test-threads"].as_str(),
        Some("num-cpus")
    );
    let workspace: Table = read(&root.join("Cargo.toml")).parse().unwrap();
    assert_eq!(
        workspace["profile"]["dev"]["package"]["*"]["opt-level"].as_integer(),
        Some(2)
    );
}

#[test]
fn new_writes_one_settings_file_and_ignores_the_machines() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    run_new("acme", &root, &["--surfaces", "worker"]);

    let settings = read(&root.join("fun.toml"));
    assert!(
        settings.starts_with("[project]\nname = \"acme\""),
        "{settings}"
    );
    assert!(settings.contains("[apps.main]\nworker = {}"), "{settings}");
    assert!(
        !settings
            .lines()
            .any(|line| line.trim_start().starts_with('#')),
        "settings are values; what they mean is in the docs: {settings}"
    );
    assert!(!root.join("fundamental").exists(), "no settings folder");
    assert!(!root.join("config").exists(), "no config folder");
    let ignored = read(&root.join(".gitignore"));
    assert!(
        ignored.lines().any(|line| line == "/fun.local.toml"),
        "{ignored}"
    );
    let manifest =
        fundamental_manifest::Manifest::load(&root).expect("the generated settings load");
    assert_eq!(manifest.files(), [PathBuf::from("fun.toml")]);
}

#[test]
fn the_app_defaults_to_main() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    run_new("acme", &root, &["--surfaces", "worker"]);

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(app_toml.contains("name = \"main\""), "{app_toml}");

    let main = read(&root.join("apps/main/src/main.rs"));
    assert!(main.contains("main::app().run()"), "{main}");

    let fundamental = manifest_text(&root);
    assert!(fundamental.contains("[apps.main]"), "{fundamental}");
    assert!(fundamental.contains("name = \"acme\""), "{fundamental}");
}

#[test]
fn a_custom_app_name_sanitizes_its_crate_and_threads_everywhere() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    run_new("acme", &root, &["--surfaces", "worker", "--app", "my-svc"]);

    let app_toml = read(&root.join("apps/my-svc/Cargo.toml"));
    assert!(app_toml.contains("name = \"my_svc\""), "{app_toml}");

    let main = read(&root.join("apps/my-svc/src/main.rs"));
    assert!(main.contains("my_svc::app().run()"), "{main}");
    let lib = read(&root.join("apps/my-svc/src/lib.rs"));
    assert!(lib.contains("fundamental::app!()"), "{lib}");

    let fundamental = manifest_text(&root);
    assert!(fundamental.contains("[apps.my-svc]"), "{fundamental}");
    assert!(fundamental.contains("name = \"acme\""), "{fundamental}");

    let workspace = read(&root.join("Cargo.toml"));
    assert!(
        workspace.contains("members = [\"domain/acme\", \"apps/my-svc\"]"),
        "{workspace}"
    );
}

#[test]
fn a_custom_socket_port_lands_in_the_manifest() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("p");
    run_new("p", &root, &["--surfaces", "socket", "--port", "8443"]);

    let toml = manifest_text(&root);
    assert!(toml.contains("socket = { port = 8443 }"), "{toml}");
}

#[test]
fn a_database_choice_writes_config_and_enables_the_feature() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("d");
    run_new("d", &root, &["--surfaces", "worker", "--db", "sql"]);

    let toml = manifest_text(&root);
    assert!(toml.contains("[apps.main.database.sql]"), "{toml}");
    assert!(toml.contains("url = "), "{toml}");

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(app_toml.contains("\"sql\""), "{app_toml}");

    assert!(
        !root.join("apps/main/migrations").exists(),
        "config-only db must not scaffold migrations/"
    );
}

#[test]
fn cql_writes_a_keyspace_stub_and_the_cql_feature() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("sc");
    run_new("sc", &root, &["--surfaces", "worker", "--db", "cql"]);

    let toml = manifest_text(&root);
    assert!(toml.contains("[apps.main.database.cql]"), "{toml}");
    assert!(toml.contains("keyspace = \"main\""), "{toml}");

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(app_toml.contains("\"cql\""), "{app_toml}");
}

#[test]
fn typeql_writes_a_local_typedb_stub_and_wires_the_app_to_migrate_from_its_models() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("graph");
    let stdout = run_new_capture("graph", &root, &["--surfaces", "api", "--db", "typeql"]);

    let toml = manifest_text(&root);
    assert!(
        toml.contains(
            "[apps.main.database.typeql]\naddress = \"localhost:1729\"\ndatabase = \"main\"\ntls = \"disabled\"\nusername = \"admin\"\npassword = \"password\"\n"
        ),
        "{toml}"
    );

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(
        app_toml
            .contains("features = [\"app\", \"api\", \"typeql\", \"migrator\", \"observability\"]"),
        "{app_toml}"
    );
    assert!(
        app_toml.contains("tokio = { workspace = true }"),
        "{app_toml}"
    );
    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(lib.ends_with("migrations.\npub mod typedb;\n"), "{lib}");
    let schema = read(&root.join("apps/main/src/typedb.rs"));
    assert!(
        schema.contains("pub fn schema() -> TypeqlSchema"),
        "{schema}"
    );
    assert!(
        !schema.contains("fn connect("),
        "the app opens the pool itself: {schema}"
    );
    assert!(
        schema.contains("served.typeql_pool(\"default\")"),
        "{schema}"
    );
    let migrate = read(&root.join("apps/main/src/bin/migrate.rs"));
    assert!(
        migrate.contains("typeql = (typeql_pool(app, \"default\").await?, schema),"),
        "{migrate}"
    );
    assert!(
        migrate.contains("migrations_dir = \"apps/main/migrations\""),
        "{migrate}"
    );
    let test = read(&root.join("apps/main/tests/migrations.rs"));
    assert!(
        test.contains("fn the_models_are_their_migrations()"),
        "{test}"
    );
    assert!(
        stdout.contains("typeql"),
        "the plan names the database: {stdout}"
    );
}

#[test]
fn typeql_with_models_starts_the_domain_with_its_registry_listed_by_the_app() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("graph");
    run_new(
        "graph",
        &root,
        &["--surfaces", "api", "--db", "typeql", "--with", "models"],
    );

    let models = read(&root.join("domain/graph/src/models/mod.rs"));
    assert!(
        models.ends_with("\n#[cfg(feature = \"typeql\")]\npub mod typedb;\n"),
        "{models}"
    );
    let registry = read(&root.join("domain/graph/src/models/typedb.rs"));
    assert!(
        registry.contains("pub fn register(schema: TypeqlSchema) -> TypeqlSchema {\n    schema\n}"),
        "{registry}"
    );
    let domain_toml = read(&root.join("domain/graph/Cargo.toml"));
    assert!(
        domain_toml.contains("typeql = [\"fundamental/typeql\"]"),
        "{domain_toml}"
    );
    let schema = read(&root.join("apps/main/src/typedb.rs"));
    assert!(
        schema.contains("= &[domain_graph::models::typedb::register];"),
        "{schema}"
    );
}

#[test]
fn a_web_apps_typedb_wiring_is_of_its_server_build() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("site");
    run_new("site", &root, &["--surfaces", "web", "--db", "sql,typeql"]);

    let toml = manifest_text(&root);
    assert!(toml.contains("[apps.main.database.sql]"), "{toml}");
    assert!(toml.contains("[apps.main.database.typeql]"), "{toml}");
    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(
        app_toml.contains(
            "\"fundamental/typeql\", \"fundamental/migrator\", \"fundamental/observability\"]"
        ),
        "{app_toml}"
    );
    assert!(
        app_toml.contains(
            "[[bin]]\nname = \"migrate\"\npath = \"src/bin/migrate.rs\"\nrequired-features = [\"ssr\"]\n"
        ),
        "{app_toml}"
    );
    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.ends_with("#[cfg(feature = \"ssr\")]\npub mod typedb;\n"),
        "{lib}"
    );
}

#[test]
fn a_native_only_app_with_typedb_gets_its_settings_and_no_migrate_binary() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("desk");
    run_new("desk", &root, &["--surfaces", "native", "--db", "typeql"]);

    assert!(manifest_text(&root).contains("[apps.main.database.typeql]"));
    assert!(!root.join("apps/main/src/typedb.rs").exists());
    assert!(!root.join("apps/main/src/bin/migrate.rs").exists());
}

#[test]
fn typeql_is_refused_as_the_sync_store() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("sy");
    let out = Command::new(env!("CARGO_BIN_EXE_fun"))
        .args(["new", "sy"])
        .arg(&root)
        .args([
            "--surfaces",
            "sync",
            "--db",
            "sql",
            "--sync-store",
            "typeql",
        ])
        .output()
        .expect("spawn fun");

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_112"),
        "expected NoSliceStore: {stderr}"
    );
    assert!(!root.exists(), "a refused project wrote something");
}

#[test]
fn both_databases_can_be_selected_together() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("both");
    run_new("both", &root, &["--surfaces", "worker", "--db", "sql,cql"]);

    let toml = manifest_text(&root);
    assert!(toml.contains("[apps.main.database.sql]"), "{toml}");
    assert!(toml.contains("[apps.main.database.cql]"), "{toml}");

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(app_toml.contains("\"sql\""), "{app_toml}");
    assert!(app_toml.contains("\"cql\""), "{app_toml}");
}

#[test]
fn an_unknown_database_is_rejected() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("bad");
    let status = Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .arg("new")
        .arg("bad")
        .arg(&root)
        .args(["--surfaces", "worker", "--db", "mongo"])
        .status()
        .expect("spawn fun");
    assert!(!status.success(), "unknown --db must fail");
    assert!(!root.exists(), "a rejected run must not scaffold anything");
}

#[test]
fn a_missing_name_under_yes_fails() {
    let status = Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .arg("new")
        .arg("--yes")
        .status()
        .expect("spawn fun");
    assert!(!status.success(), "`fun new --yes` with no name must fail");
}

#[test]
fn worker_app_emits_a_binary_and_a_domain() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("w");
    run_new("w", &root, &["--surfaces", "worker"]);

    assert!(
        root.join("domain/w/Cargo.toml").exists(),
        "app project must still emit the domain crate"
    );

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(lib.contains(".worker(register_workers)"), "{lib}");
    assert!(
        lib.contains("fundamental::mount_workers! { on_hello }"),
        "{lib}"
    );

    let toml = manifest_text(&root);
    assert!(toml.contains("[apps.main]"), "{toml}");
    assert!(toml.contains("worker = {}"), "{toml}");
    assert!(!toml.contains("socket"), "{toml}");

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(app_toml.contains("\"nats\""), "{app_toml}");
    assert!(app_toml.contains("\"app\""), "{app_toml}");
    assert!(
        app_toml.contains("fundamental = { workspace = true, features = ["),
        "{app_toml}"
    );
    assert!(
        app_toml.contains("domain_w = { workspace = true, features = [\"server\", \"events\"] }"),
        "{app_toml}"
    );

    let workspace = read(&root.join("Cargo.toml"));
    assert!(
        workspace.contains("members = [\"domain/w\", \"apps/main\"]"),
        "{workspace}"
    );
    assert!(
        workspace
            .contains("fundamental = { git = \"https://github.com/sounds-global/fundamental\" }"),
        "{workspace}"
    );
}

#[test]
fn socket_app_emits_a_keyed_socket_surface_with_a_port() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("s");
    run_new("s", &root, &["--surfaces", "socket"]);

    let toml = manifest_text(&root);
    assert!(toml.contains("[apps.main]"), "{toml}");
    assert!(toml.contains("socket = { port = 9000 }"), "{toml}");
    assert!(!toml.contains("worker"), "{toml}");

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains(".socket(|router| router.route(on_ping_route()))"),
        "{lib}"
    );
    assert!(
        lib.contains(".socket_config(fundamental::ws::WsConfig::public)"),
        "{lib}"
    );

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(app_toml.contains("\"ws\""), "{app_toml}");
}

#[test]
fn both_surfaces_emit_worker_and_socket() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("b");
    run_new("b", &root, &["--surfaces", "worker,socket"]);

    let toml = manifest_text(&root);
    assert!(toml.contains("worker = {}"), "{toml}");
    assert!(toml.contains("socket = { port = 9000 }"), "{toml}");

    let main = read(&root.join("apps/main/src/main.rs"));
    assert!(main.contains("main::app().run()"), "{main}");
    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(lib.contains(".worker(register_workers)"), "{lib}");
    assert!(
        lib.contains(".socket(|router| router.route(on_ping_route()))"),
        "{lib}"
    );
    assert!(lib.contains("subscribe as nats_subscribe"), "{lib}");
    assert!(lib.contains("subscribe as ws_subscribe"), "{lib}");

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(app_toml.contains("\"nats\""), "{app_toml}");
    assert!(app_toml.contains("\"ws\""), "{app_toml}");
    assert!(app_toml.contains("\"app\""), "{app_toml}");
}

#[test]
fn output_speaks_the_structured_bar_language() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("vis");
    let stdout = run_new_capture("vis", &root, &["--surfaces", "worker"]);

    assert!(stdout.contains("fundamental"), "{stdout}");
    assert!(stdout.contains("▌ Review"), "{stdout}");
    assert!(stdout.contains("▌ Created vis"), "{stdout}");
    assert!(stdout.contains("▌ Next steps"), "{stdout}");
    assert!(stdout.contains("→ cargo run"), "{stdout}");

    for line in stdout.lines() {
        assert!(
            !line.trim_start().starts_with('#'),
            "a note still reads as a shell comment: {line:?}"
        );
    }
    assert!(
        !stdout.contains("v Created"),
        "old fake checkmark survived: {stdout}"
    );
}

/// The `git` URL of the dependency at `path` (tables, then the dependency) in the manifest at
/// `manifest`.
fn git_url_of(manifest: &Path, path: &[&str]) -> String {
    let table: Table = read(manifest).parse().unwrap();
    let mut value = &toml::Value::Table(table);
    for key in path {
        value = value
            .get(key)
            .unwrap_or_else(|| panic!("{} has no {path:?}", manifest.display()));
    }
    value
        .get("git")
        .and_then(toml::Value::as_str)
        .unwrap_or_else(|| panic!("{path:?} in {} names no git URL", manifest.display()))
        .to_owned()
}

/// Runs `fun new acme --yes` and returns the run's stdout with the `fundamental` git URL its
/// workspace manifest was written with. The `TempDir` holds the project and must outlive the
/// test's use of it.
fn new_acme_note_and_url() -> (TempDir, String, String) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    let stdout = run_new_capture("acme", &root, &["--yes"]);
    let url = git_url_of(
        &root.join("Cargo.toml"),
        &["workspace", "dependencies", "fundamental"],
    );
    (tmp, stdout, url)
}

#[test]
fn the_url_written_is_https() {
    let (_tmp, _stdout, url) = new_acme_note_and_url();
    assert!(
        url.starts_with("https://"),
        "the URL written is https: {url}"
    );
}

#[test]
fn the_closing_note_names_the_workspace_url() {
    let (_tmp, stdout, url) = new_acme_note_and_url();
    assert!(stdout.contains(&url), "the note names {url}: {stdout}");
}

#[test]
fn the_closing_note_asks_for_no_ssh_key() {
    let (_tmp, stdout, _url) = new_acme_note_and_url();
    assert!(
        !stdout.contains("SSH") && !stdout.contains("key"),
        "the note asks for no SSH key: {stdout}"
    );
}

#[test]
fn the_closing_note_keeps_the_local_path_hint() {
    let (_tmp, stdout, _url) = new_acme_note_and_url();
    assert!(
        stdout.contains("`path`"),
        "the note still says a local checkout can be used through a `path`: {stdout}"
    );
}

#[test]
fn the_native_crate_is_fetched_from_the_same_url_as_the_workspace() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    run_new_capture("acme", &root, &["--surfaces", "web,native", "--yes"]);

    let workspace = git_url_of(
        &root.join("Cargo.toml"),
        &["workspace", "dependencies", "fundamental"],
    );
    let native = git_url_of(
        &root.join("apps/main/native/Cargo.toml"),
        &["build-dependencies", "fundamental_build"],
    );
    assert_eq!(native, workspace);
}

#[test]
fn quiet_silences_stdout() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("hush");
    let stdout = run_new_capture("hush", &root, &["--yes", "--quiet"]);
    assert!(
        stdout.trim().is_empty(),
        "--quiet must silence stdout: {stdout:?}"
    );
    assert!(root.join("fun.toml").exists());
}

const ONE_LINE_MAIN: &str = "fn main() -> std::process::ExitCode {\n    main::app().run()\n}\n";

fn assert_runs_in_one_line(root: &Path) {
    let main = read(&root.join("apps/main/src/main.rs"));
    assert!(main.ends_with(ONE_LINE_MAIN), "{main}");
}

/// Each shape is generated in a directory of its own name, so they share one build directory.
fn assert_shape_builds_clean(surfaces: &str, extra: &[&str]) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("shapeproof");
    let mut args = vec!["--surfaces", surfaces];
    args.extend(extra);
    run_new("shapeproof", &root, &args);
    assert_runs_in_one_line(&root);
    build_against_this_checkout(&root);

    let output = cargo_in_generated(&root, &["clippy", "--all-targets", "--", "-D", "warnings"]);

    assert!(
        output.status.success(),
        "the generated {surfaces} project is not clippy-clean:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// With a database, so the domain's engine feature and `domain/server` are exercised.
#[test]
fn generated_worker_project_builds() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("buildproof");
    run_new(
        "buildproof",
        &root,
        &["--surfaces", "worker", "--db", "sql"],
    );
    assert_runs_in_one_line(&root);

    build_against_this_checkout(&root);

    let output = cargo_in_generated(&root, &["build"]);

    assert!(
        output.status.success(),
        "generated project failed to build:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn generated_web_and_worker_project_builds_clean_under_clippy() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("lintproof");
    run_new(
        "lintproof",
        &root,
        &["--surfaces", "web,worker", "--db", "sql"],
    );
    assert_runs_in_one_line(&root);
    build_against_this_checkout(&root);

    let output = cargo_in_generated(&root, &["clippy", "--all-targets", "--", "-D", "warnings"]);

    assert!(
        output.status.success(),
        "generated project is not clippy-clean:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn generated_web_project_builds_clean_under_clippy() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("siteproof");
    run_new("siteproof", &root, &["--surfaces", "web"]);
    assert_runs_in_one_line(&root);
    build_against_this_checkout(&root);

    let output = cargo_in_generated(&root, &["clippy", "--all-targets", "--", "-D", "warnings"]);

    assert!(
        output.status.success(),
        "generated web project is not clippy-clean:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn generated_api_project_builds() {
    assert_shape_builds_clean("api", &[]);
}

#[test]
fn generated_socket_project_builds() {
    assert_shape_builds_clean("socket", &[]);
}

#[test]
fn generated_sync_project_builds() {
    assert_shape_builds_clean("sync", &["--db", "sql"]);
}

#[test]
fn generated_web_and_api_project_builds() {
    assert_shape_builds_clean("web,api", &[]);
}

#[test]
fn generated_web_worker_and_socket_project_builds() {
    assert_shape_builds_clean("web,worker,socket", &[]);
}

#[test]
fn generated_api_project_with_typedb_builds() {
    assert_shape_builds_clean("api", &["--db", "typeql", "--with", "models"]);
}

#[test]
fn generated_web_project_with_typedb_beside_sql_builds() {
    assert_shape_builds_clean("web", &["--db", "sql,typeql"]);
}

#[test]
fn generated_every_surface_project_builds() {
    assert_shape_builds_clean("web,api,worker,socket,sync", &["--db", "sql"]);
}

#[test]
fn a_project_with_an_added_domain_builds() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("domainproof");
    run_new(
        "domainproof",
        &root,
        &[
            "--surfaces",
            "worker",
            "--domain",
            "shared",
            "--with",
            "models",
        ],
    );
    let added = fun_in(
        &root,
        &[
            "add",
            "domain",
            "billing",
            "--with",
            "models,actions",
            "--app",
            "main",
            "--on",
            "shared",
        ],
    );
    assert!(
        added.status.success(),
        "fun add domain failed:\n{}",
        String::from_utf8_lossy(&added.stderr)
    );
    build_against_this_checkout(&root);

    let output = cargo_in_generated(&root, &["build"]);

    assert!(
        output.status.success(),
        "the project with an added domain does not build:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn add_surface_then_builds() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("shapeproof");
    run_new("shapeproof", &root, &["--surfaces", "worker"]);
    for kind in ["socket", "api"] {
        let added = fun_in(&root, &["add", "surface", kind]);
        assert!(
            added.status.success(),
            "fun add surface {kind} failed:\n{}",
            String::from_utf8_lossy(&added.stderr)
        );
    }
    assert_runs_in_one_line(&root);
    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains(".socket(|router| router.route(on_ping_route()))"),
        "{lib}"
    );
    assert!(lib.contains(".api(register_api)"), "{lib}");
    build_against_this_checkout(&root);

    let output = cargo_in_generated(&root, &["clippy", "--all-targets", "--", "-D", "warnings"]);

    assert!(
        output.status.success(),
        "the app with added surfaces is not clippy-clean:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Points the git sources at this checkout; `fundamental_build` and `fundamental_messages_build` at their own.
/// Every manifest is rewritten, the nested crates' too (an app's islands, native and hooks).
fn build_against_this_checkout(root: &Path) {
    let git = "https://github.com/sounds-global/fundamental";
    let repo = repo_root();
    let mut manifests = vec![root.join("Cargo.toml")];
    for members in ["apps", "domain"] {
        manifests_under(&root.join(members), &mut manifests);
    }
    for manifest in manifests {
        let patched = read(&manifest)
            .replace(
                &format!("fundamental_build = {{ git = \"{git}\" }}"),
                &format!(
                    "fundamental_build = {{ path = {:?} }}",
                    repo.join("crates/build")
                ),
            )
            .replace(
                &format!("fundamental_messages_build = {{ git = \"{git}\" }}"),
                &format!(
                    "fundamental_messages_build = {{ path = {:?} }}",
                    repo.join("crates/messages_build")
                ),
            )
            .replace(
                &format!("git = \"{git}\""),
                &format!("path = {:?}", repo.display()),
            );
        fs::write(&manifest, patched).unwrap();
    }
}

/// Adds the `Cargo.toml` of every crate under `dir`, at any depth, to `found`.
fn manifests_under(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.is_dir() {
            manifests_under(&path, found);
        } else if path.file_name().is_some_and(|name| name == "Cargo.toml") {
            found.push(path);
        }
    }
}

fn worker_project() -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("app");
    run_new("app", &root, &["--surfaces", "worker"]);
    (tmp, root)
}

/// A project split by hand: its one domain crate at `domain/shared` as `domain_shared`, which the
/// workspace does not declare and the app depends on by path as `domain`, members listed by glob.
fn hand_split_project() -> (TempDir, PathBuf) {
    let (tmp, root) = worker_project();
    fs::rename(root.join("domain/app"), root.join("domain/shared")).unwrap();
    rewrite(&root.join("domain/shared/Cargo.toml"), |text| {
        text.replacen("name = \"domain_app\"", "name = \"domain_shared\"", 1)
    });
    rewrite(&root.join("apps/main/Cargo.toml"), |text| {
        text.replace(
            "domain_app = { workspace = true",
            "domain = { package = \"domain_shared\", path = \"../../domain/shared\"",
        )
    });
    rewrite(&root.join("Cargo.toml"), |text| {
        let start = text.find("members = [").expect("a members array");
        let end = start + text[start..].find(']').expect("its end") + 1;
        format!(
            "{}members = [\"domain/*\", \"apps/*\"]{}",
            &text[..start],
            &text[end..]
        )
        .lines()
        .filter(|line| !line.starts_with("domain_app = "))
        .map(|line| format!("{line}\n"))
        .collect()
    });
    (tmp, root)
}

/// Adds the worker app `billing` to the project at `root`.
fn add_billing_app(root: &Path) {
    let out = fun_in(
        root,
        &["add", "app", "billing", "--surfaces", "worker", "--yes"],
    );
    assert!(out.status.success(), "add app failed: {out:?}");
}

/// Declares the domain `name` of the project at `root` in the root `[workspace.dependencies]`,
/// with the line `CLI_089` prints.
fn declare_domain(root: &Path, name: &str) {
    rewrite(&root.join("Cargo.toml"), |text| {
        text.replacen(
            "[workspace.dependencies]\n",
            &format!("[workspace.dependencies]\ndomain_{name} = {{ path = \"domain/{name}\" }}\n"),
            1,
        )
    });
}

#[test]
fn an_app_added_beside_a_hand_split_domain_the_workspace_does_not_declare_is_refused() {
    let (_tmp, root) = hand_split_project();
    let out = add_billing_with(&root, &["--surfaces", "worker"]);

    assert!(!out.status.success(), "the domain has no name of its own");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[CLI_089]: the domain crate `domain_shared`")
            && stderr.contains("domain_shared = { path = \"domain/shared\" }"),
        "{stderr}"
    );
    assert!(
        !root.join("apps/billing").exists(),
        "nothing is written when refused"
    );
}

#[test]
fn an_app_added_beside_a_hand_split_domain_once_declared_depends_on_it_by_its_own_name() {
    let (_tmp, root) = hand_split_project();
    declare_domain(&root, "shared");
    add_billing_app(&root);

    let dependencies = dependencies_of(&root, "apps/billing/Cargo.toml");
    assert_eq!(
        dependencies["domain_shared"]["workspace"].as_bool(),
        Some(true),
        "{dependencies}"
    );
    assert!(!dependencies.contains_key("domain"), "{dependencies}");
}

#[test]
fn an_app_added_beside_a_hand_split_domain_is_already_a_member_by_the_glob() {
    let (_tmp, root) = hand_split_project();
    declare_domain(&root, "shared");
    let members_before = read(&root.join("Cargo.toml"));
    add_billing_app(&root);

    assert_eq!(read(&root.join("Cargo.toml")), members_before);
}

#[test]
fn a_hand_split_project_with_an_app_added_is_a_graph_cargo_resolves() {
    let (_tmp, root) = hand_split_project();
    declare_domain(&root, "shared");
    add_billing_app(&root);

    assert_workspace_resolves(&root);
}

/// Points the workspace's git sources at this checkout and asks cargo to resolve the graph.
fn assert_workspace_resolves(root: &Path) {
    let git = "https://github.com/sounds-global/fundamental";
    let repo = repo_root();
    let workspace_cargo = root.join("Cargo.toml");
    let local = read(&workspace_cargo).replace(
        &format!("git = \"{git}\""),
        &format!("path = {:?}", repo.display()),
    );
    fs::write(&workspace_cargo, local).unwrap();
    let metadata = cargo_in_generated(root, &["metadata", "--format-version", "1"]);
    assert!(
        metadata.status.success(),
        "the workspace does not resolve:\n{}",
        String::from_utf8_lossy(&metadata.stderr)
    );
}

#[test]
fn a_project_with_an_added_domain_is_a_graph_cargo_resolves() {
    let (_tmp, root) = worker_project();
    let web = fun_in(&root, &["add", "app", "web", "--surfaces", "web", "--yes"]);
    assert!(web.status.success(), "add app failed: {web:?}");
    let added = fun_in(
        &root,
        &[
            "add", "domain", "billing", "--with", "models", "--app", "main,web", "--on", "app",
        ],
    );
    assert!(added.status.success(), "add domain failed: {added:?}");

    assert_workspace_resolves(&root);
}

#[test]
fn an_app_added_to_a_new_project_depends_on_the_domain_by_name() {
    let (_tmp, root) = worker_project();
    add_billing_app(&root);

    let app_toml = read(&root.join("apps/billing/Cargo.toml"));
    assert!(
        app_toml.contains("domain_app = { workspace = true, features = [\"server\", \"events\"] }"),
        "{app_toml}"
    );
}

#[test]
fn a_new_project_with_an_app_added_is_a_graph_cargo_resolves() {
    let (_tmp, root) = worker_project();
    add_billing_app(&root);

    assert_workspace_resolves(&root);
}

/// The `sqlx-sqlite` patch an earlier `fun` wrote, which a workspace keeps until its owner removes it.
const SQLX_SQLITE_PATCH: &str = "\n[patch.crates-io]\nsqlx-sqlite = { git = \"https://github.com/sounds-global/fundamental\" }\n";

/// A worker project whose workspace still carries the `sqlx-sqlite` patch an earlier `fun` wrote.
fn patched_worker_project() -> (TempDir, PathBuf) {
    let (tmp, root) = worker_project();
    let manifest = root.join("Cargo.toml");
    let mut text = read(&manifest);
    assert!(!text.contains("[patch"), "{text}");
    text.push_str(SQLX_SQLITE_PATCH);
    fs::write(&manifest, text).unwrap();
    (tmp, root)
}

/// Adds the worker app `billing` with the database `db` to the project at `root`; its stdout.
fn add_billing_app_with_db(root: &Path, db: &str) -> String {
    let out = fun_in(
        root,
        &[
            "add",
            "app",
            "billing",
            "--surfaces",
            "worker",
            "--db",
            db,
            "--yes",
        ],
    );
    assert!(out.status.success(), "add app failed: {out:?}");
    String::from_utf8(out.stdout).expect("stdout is utf-8")
}

/// rusqlite, which a native app pulls, and sqlx, which a SQL database pulls, resolve together
/// with no patch. Slow and bounded: `builds` puts it in the `cargo-builds` group of
/// `.config/nextest.toml`, out of the default run.
#[test]
fn a_native_project_given_a_sql_database_builds_a_graph_with_no_patch() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("app");
    run_new("app", &root, &["--surfaces", "native", "--yes"]);
    let stdout = add_billing_app_with_db(&root, "sql");

    assert_no_patch(&root, &stdout);
    assert_resolves_against_this_checkout_with_no_patch_warning(&root, "native with sql");
}

/// `fun new <name> <extra> --yes`, pointed at this checkout: its workspace patches no crate, and
/// cargo resolves it without the warning a patch outside the crate graph prints on every command.
/// Each `name` resolves in a build directory of its own.
fn assert_new_project_resolves_with_no_patch(name: &str, extra: &[&str]) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join(name);
    let mut args = extra.to_vec();
    args.push("--yes");
    run_new(name, &root, &args);
    let manifest = read(&root.join("Cargo.toml"));
    assert!(
        !manifest.contains("[patch") && !manifest.contains("sqlx-sqlite"),
        "the {extra:?} workspace patches a crate:\n{manifest}"
    );
    assert_resolves_against_this_checkout_with_no_patch_warning(&root, &format!("{extra:?}"));
}

/// Points every manifest of the workspace at `root`, nested crates' too, at this checkout, and
/// asserts cargo resolves it without the warning a patch outside the crate graph prints on every
/// command. `label` names the workspace in a failure.
fn assert_resolves_against_this_checkout_with_no_patch_warning(root: &Path, label: &str) {
    build_against_this_checkout(root);

    let metadata = cargo_in_generated(root, &["metadata", "--format-version", "1"]);

    let stderr = String::from_utf8_lossy(&metadata.stderr);
    assert!(
        metadata.status.success(),
        "the {label} workspace does not resolve:\n{stderr}"
    );
    assert!(
        !stderr.contains("was not used in the crate graph"),
        "the {label} workspace warns of an unused patch:\n{stderr}"
    );
}

#[test]
fn a_new_library_builds_a_graph_with_no_patch() {
    assert_new_project_resolves_with_no_patch("patchlib", &[]);
}

#[test]
fn a_new_worker_project_builds_a_graph_with_no_patch() {
    assert_new_project_resolves_with_no_patch("patchworker", &["--surfaces", "worker"]);
}

#[test]
fn a_new_socket_project_builds_a_graph_with_no_patch() {
    assert_new_project_resolves_with_no_patch("patchsocket", &["--surfaces", "socket"]);
}

#[test]
fn a_new_api_project_builds_a_graph_with_no_patch() {
    assert_new_project_resolves_with_no_patch("patchapi", &["--surfaces", "api"]);
}

#[test]
fn a_new_web_project_builds_a_graph_with_no_patch() {
    assert_new_project_resolves_with_no_patch("patchweb", &["--surfaces", "web"]);
}

#[test]
fn a_new_web_project_with_a_sql_database_builds_a_graph_with_no_patch() {
    assert_new_project_resolves_with_no_patch("patchwebsql", &["--surfaces", "web", "--db", "sql"]);
}

#[test]
fn a_new_sync_project_builds_a_graph_with_no_patch() {
    assert_new_project_resolves_with_no_patch("patchsync", &["--surfaces", "sync"]);
}

#[test]
fn a_new_native_project_builds_a_graph_with_no_patch() {
    assert_new_project_resolves_with_no_patch("patchnative", &["--surfaces", "native"]);
}

/// Runs `fun` with `args` in the project at `root`, which must succeed; its stdout.
fn fun_stdout(root: &Path, args: &[&str]) -> String {
    let out = fun_in(root, args);
    assert!(out.status.success(), "fun {args:?} failed: {out:?}");
    String::from_utf8(out.stdout).expect("stdout is utf-8")
}

/// Asserts the workspace at `root` patches no crate and `stdout` names no `sqlx-sqlite` patch.
fn assert_no_patch(root: &Path, stdout: &str) {
    let manifest = read(&root.join("Cargo.toml"));
    assert!(!manifest.contains("[patch"), "{manifest}");
    assert!(!manifest.contains("sqlx-sqlite"), "{manifest}");
    assert!(!stdout.contains("sqlx-sqlite"), "{stdout}");
}

#[test]
fn adding_an_app_adds_no_patch_whatever_its_surfaces_and_database() {
    for (surfaces, db) in [
        ("worker", Some("sql")),
        ("api", None),
        ("web", None),
        ("native", None),
        ("native", Some("cql")),
    ] {
        let (_tmp, root) = worker_project();
        let mut args = vec!["add", "app", "billing", "--surfaces", surfaces, "--yes"];
        if let Some(db) = db {
            args.extend(["--db", db]);
        }

        let stdout = fun_stdout(&root, &args);

        assert_no_patch(&root, &stdout);
    }
}

#[test]
fn adding_a_surface_adds_no_patch() {
    for kind in ["api", "socket", "sync", "web", "native"] {
        let (_tmp, root) = worker_project();

        let stdout = fun_stdout(&root, &["add", "surface", kind]);

        assert_no_patch(&root, &stdout);
    }
}

#[test]
fn adding_a_worker_surface_adds_no_patch() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("app");
    run_new("app", &root, &["--surfaces", "api", "--yes"]);

    let stdout = fun_stdout(&root, &["add", "surface", "worker"]);

    assert_no_patch(&root, &stdout);
}

#[test]
fn adding_to_a_workspace_with_the_patch_leaves_the_patch_as_it_was() {
    let (_tmp, root) = patched_worker_project();

    let stdouts = [
        fun_stdout(&root, &["add", "surface", "api"]),
        add_billing_app_with_db(&root, "sql"),
        fun_stdout(
            &root,
            &["add", "domain", "ledger", "--with", "events", "--yes"],
        ),
    ];

    let manifest = read(&root.join("Cargo.toml"));
    assert_eq!(manifest.matches("sqlx-sqlite").count(), 1, "{manifest}");
    assert!(manifest.contains(SQLX_SQLITE_PATCH), "{manifest}");
    for stdout in stdouts {
        assert!(!stdout.contains("sqlx-sqlite"), "{stdout}");
    }
}

#[test]
fn a_refused_surface_leaves_the_workspace_manifest_as_it_was() {
    let (_tmp, root) = worker_project();
    let before = read(&root.join("Cargo.toml"));

    let out = fun_in(&root, &["add", "surface", "api", "--app", "nowhere"]);

    assert!(!out.status.success(), "{out:?}");
    assert_eq!(read(&root.join("Cargo.toml")), before);
}

#[test]
fn a_refused_app_leaves_the_workspace_manifest_as_it_was() {
    let (_tmp, root) = worker_project();
    let before = read(&root.join("Cargo.toml"));

    let out = fun_in(&root, &["add", "app", "main", "--surfaces", "api", "--yes"]);

    assert!(!out.status.success(), "{out:?}");
    assert_eq!(read(&root.join("Cargo.toml")), before);
}

/// A library-only project, whose workspace has no app.
fn library_project() -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    run_new("acme", &root, &["--yes"]);
    assert!(!read(&root.join("Cargo.toml")).contains("[patch"));
    (tmp, root)
}

#[test]
fn adding_a_domain_adds_no_patch_whatever_it_declares() {
    for with in [
        "events",
        "slices",
        "projections",
        "none",
        "models,actions,authz,messages",
    ] {
        let (_tmp, root) = library_project();

        let stdout = fun_stdout(
            &root,
            &["add", "domain", "billing", "--with", with, "--yes"],
        );

        assert_no_patch(&root, &stdout);
    }
}

#[test]
fn a_refused_domain_leaves_the_workspace_manifest_as_it_was() {
    let (_tmp, root) = library_project();
    let before = read(&root.join("Cargo.toml"));

    let out = fun_in(
        &root,
        &["add", "domain", "acme", "--with", "events", "--yes"],
    );

    assert!(!out.status.success(), "{out:?}");
    assert_eq!(read(&root.join("Cargo.toml")), before);
}

/// Adds the app `billing`, a worker with an API, to the project at `root`.
fn add_billing_api_app(root: &Path) {
    let out = fun_in(
        root,
        &["add", "app", "billing", "--surfaces", "worker,api", "--yes"],
    );
    assert!(out.status.success(), "add app failed: {out:?}");
}

#[test]
fn an_app_added_to_a_single_domain_project_keeps_the_domain_alias() {
    let (_tmp, root) = single_domain_project();
    add_billing_api_app(&root);

    let app_toml = read(&root.join("apps/billing/Cargo.toml"));
    assert!(
        app_toml
            .contains("domain = { path = \"../../domain\", features = [\"server\", \"events\"] }"),
        "{app_toml}"
    );
}

#[test]
fn the_comments_of_an_app_added_to_a_single_domain_project_name_domain() {
    let (_tmp, root) = single_domain_project();
    add_billing_api_app(&root);

    let lib = read(&root.join("apps/billing/src/lib.rs"));
    assert!(
        lib.contains("// List each `domain::<Action>` this API serves."),
        "{lib}"
    );
}

#[test]
fn a_single_domain_project_with_an_app_added_is_a_graph_cargo_resolves() {
    let (_tmp, root) = single_domain_project();
    add_billing_api_app(&root);

    assert_workspace_resolves(&root);
}

/// Adds the sync surface to the app `main` of the project at `root`, answering what it printed.
fn add_sync_surface(root: &Path) -> String {
    let out = fun_in(root, &["add", "surface", "sync"]);
    assert!(out.status.success(), "add surface failed: {out:?}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn a_sync_surface_added_to_a_new_project_asks_the_named_domain_for_its_slices() {
    let (_tmp, root) = worker_project();
    add_sync_surface(&root);

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(
        app_toml.contains(
            "domain_app = { workspace = true, features = [\"sync-server\", \"server\", \"events\"] }"
        ),
        "{app_toml}"
    );
}

#[test]
fn the_comments_of_a_sync_surface_added_to_a_new_project_name_the_domain_by_its_package() {
    let (_tmp, root) = worker_project();
    add_sync_surface(&root);

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains("// List each `domain_app::slices::<Slice>` this surface serves."),
        "{lib}"
    );
}

#[test]
fn a_sync_surface_added_to_a_single_domain_project_asks_domain_for_its_slices() {
    let (_tmp, root) = single_domain_project();
    add_sync_surface(&root);

    let app_toml = read(&root.join("apps/main/Cargo.toml"));
    assert!(
        app_toml.contains(
            "domain = { path = \"../../domain\", features = [\"sync-server\", \"server\", \"events\"] }"
        ),
        "{app_toml}"
    );
}

#[test]
fn the_comments_of_a_sync_surface_added_to_a_single_domain_project_name_domain() {
    let (_tmp, root) = single_domain_project();
    add_sync_surface(&root);

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains("// List each `domain::slices::<Slice>` this surface serves."),
        "{lib}"
    );
}

#[test]
fn a_sync_surface_added_to_an_app_that_names_no_domain_names_the_projects_only_domain() {
    let (_tmp, root) = worker_project();
    rewrite(&root.join("apps/main/Cargo.toml"), |text| {
        text.lines()
            .filter(|line| !line.starts_with("domain_app = "))
            .map(|line| format!("{line}\n"))
            .collect()
    });

    let stdout = add_sync_surface(&root);
    assert!(
        stdout.contains("enable `domain_app/sync-server` on the app's domain dependency"),
        "{stdout}"
    );
}

/// What `fun add surface sync` prints for an app whose library has no `app()` to edit.
fn sync_hint_without_an_app_fn(root: &Path) -> String {
    fs::write(root.join("apps/main/src/lib.rs"), "pub fn nothing() {}\n").unwrap();
    let out = fun_in(root, &["add", "surface", "sync"]);
    assert!(out.status.success(), "add surface failed: {out:?}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn the_hint_for_a_sync_surface_added_by_hand_names_the_domain_by_its_package() {
    let (_tmp, root) = worker_project();

    let stdout = sync_hint_without_an_app_fn(&root);
    assert!(
        stdout.contains("enable `domain_app/sync-server` on the app's domain dependency"),
        "{stdout}"
    );
}

#[test]
fn the_hint_for_a_sync_surface_added_by_hand_names_the_single_domain() {
    let (_tmp, root) = single_domain_project();

    let stdout = sync_hint_without_an_app_fn(&root);
    assert!(
        stdout.contains("enable `domain/sync-server` on the app's domain dependency"),
        "{stdout}"
    );
}

/// What `fun add surface web` prints in the project at `root`.
fn add_web_surface(root: &Path) -> String {
    let out = fun_in(root, &["add", "surface", "web"]);
    assert!(out.status.success(), "add surface failed: {out:?}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn the_islands_crate_of_a_web_surface_added_to_a_single_domain_project_depends_on_domain() {
    let (_tmp, root) = single_domain_project();
    add_web_surface(&root);

    let islands_toml = read(&root.join("apps/main/islands/Cargo.toml"));
    assert!(
        islands_toml.contains("domain = { path = \"../../../domain\" }"),
        "{islands_toml}"
    );
}

#[test]
fn the_islands_entry_of_a_web_surface_added_to_a_single_domain_project_links_domain() {
    let (_tmp, root) = single_domain_project();
    add_web_surface(&root);

    let islands = read(&root.join("apps/main/islands/src/lib.rs"));
    assert!(islands.contains("use domain as _;"), "{islands}");
}

#[test]
fn the_hints_for_a_web_surface_added_to_a_single_domain_project_name_domain() {
    let (_tmp, root) = single_domain_project();

    let stdout = add_web_surface(&root);
    assert!(stdout.contains("\"domain/server\""), "{stdout}");
}

#[test]
fn the_islands_crate_of_a_web_surface_added_to_a_new_project_depends_on_the_named_domain() {
    let (_tmp, root) = worker_project();
    add_web_surface(&root);

    let islands_toml = read(&root.join("apps/main/islands/Cargo.toml"));
    assert!(
        islands_toml.contains("domain_app = { workspace = true }"),
        "{islands_toml}"
    );
}

#[test]
fn the_islands_entry_of_a_web_surface_added_to_a_new_project_links_the_named_domain() {
    let (_tmp, root) = worker_project();
    add_web_surface(&root);

    let islands = read(&root.join("apps/main/islands/src/lib.rs"));
    assert!(islands.contains("use domain_app as _;"), "{islands}");
}

#[test]
fn the_feature_hint_for_a_web_surface_added_to_a_new_project_names_the_domain_by_its_package() {
    let (_tmp, root) = worker_project();

    let stdout = add_web_surface(&root);
    assert!(stdout.contains("\"domain_app/server\""), "{stdout}");
}

#[test]
fn the_mount_hint_for_a_web_surface_added_to_a_new_project_names_the_domain_by_its_package() {
    let (_tmp, root) = worker_project();

    let stdout = add_web_surface(&root);
    assert!(
        stdout.contains("use domain_app::CreateThing;")
            && stdout.contains("fundamental::mount_actions! { CreateThing }"),
        "{stdout}"
    );
}

#[test]
fn the_mount_hint_for_a_web_surface_added_to_a_new_project_lists_no_action_by_its_crate_path() {
    let (_tmp, root) = worker_project();

    let stdout = add_web_surface(&root);
    assert!(!stdout.contains("domain_app::CreateThing }"), "{stdout}");
}

#[test]
fn add_app_asks_which_domain_crate_when_there_are_several() {
    let (_tmp, root) = worker_project();
    let second = root.join("domain/billing");
    fs::create_dir_all(&second).unwrap();
    fs::write(
        second.join("Cargo.toml"),
        "[package]\nname = \"domain_billing\"\n",
    )
    .unwrap();
    declare_domain(&root, "billing");

    let out = fun_in(
        &root,
        &["add", "app", "billing", "--surfaces", "worker", "--yes"],
    );
    assert!(
        !out.status.success(),
        "several domain crates must not be guessed between"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_053") && stderr.contains("--domain"),
        "{stderr}"
    );

    let out = fun_in(
        &root,
        &[
            "add",
            "app",
            "billing",
            "--surfaces",
            "worker",
            "--domain",
            "billing",
            "--yes",
        ],
    );
    assert!(
        out.status.success(),
        "the named crate is used, and gains the `server` feature it lacked: {out:?}"
    );
}

/// Copies the directory `from` to `to`, files and directories alike.
fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// A worker project with two domains, `shared` and `billing`: `billing` is a copy of the crate
/// `fun new` wrote for `shared`, a member the workspace declares as a dependency like it.
fn two_domain_project() -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("app");
    run_new(
        "app",
        &root,
        &["--surfaces", "worker", "--domain", "shared"],
    );
    copy_dir(&root.join("domain/shared"), &root.join("domain/billing"));
    rewrite(&root.join("domain/billing/Cargo.toml"), |text| {
        text.replacen("name = \"domain_shared\"", "name = \"domain_billing\"", 1)
    });
    rewrite(&root.join("Cargo.toml"), |text| {
        text.replacen(
            "\"domain/shared\"",
            "\"domain/shared\", \"domain/billing\"",
            1,
        )
        .replacen(
            "domain_shared = { path = \"domain/shared\" }\n",
            "domain_shared = { path = \"domain/shared\" }\n\
             domain_billing = { path = \"domain/billing\" }\n",
            1,
        )
    });
    (tmp, root)
}

/// Runs `fun add app billing --yes` with `extra` in the project at `root`.
fn add_billing_with(root: &Path, extra: &[&str]) -> Output {
    let mut args = vec!["add", "app", "billing", "--yes"];
    args.extend(extra);
    fun_in(root, &args)
}

/// The dependency tables of the manifest at `file` under `root`.
fn dependencies_of(root: &Path, file: &str) -> Table {
    let manifest: Table = read(&root.join(file)).parse().expect("a manifest");
    manifest["dependencies"]
        .as_table()
        .expect("a [dependencies] table")
        .clone()
}

/// The `[features]` table of the manifest at `file` under `root`, empty when it has none.
fn features_of(root: &Path, file: &str) -> Table {
    let manifest: Table = read(&root.join(file)).parse().expect("a manifest");
    manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .cloned()
        .unwrap_or_default()
}

#[test]
fn an_app_added_with_two_domains_depends_on_each_by_its_own_name() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(
        &root,
        &["--surfaces", "worker", "--domain", "shared,billing"],
    );
    assert!(out.status.success(), "add app failed: {out:?}");

    let app_toml = read(&root.join("apps/billing/Cargo.toml"));
    assert!(
        app_toml.contains(
            "domain_shared = { workspace = true, features = [\"server\", \"events\"] }\n\
             domain_billing = { workspace = true, features = [\"server\", \"events\"] }\n"
        ),
        "{app_toml}"
    );
}

#[test]
fn an_app_added_with_two_domains_is_a_graph_cargo_resolves() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(
        &root,
        &["--surfaces", "worker", "--domain", "shared,billing"],
    );
    assert!(out.status.success(), "add app failed: {out:?}");

    assert_workspace_resolves(&root);
}

/// A web, API and sync app: every surface that asks its domains for a feature or mounts their items.
#[test]
fn an_app_added_with_two_domains_builds() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(
        &root,
        &[
            "--surfaces",
            "web,api,sync",
            "--db",
            "sql",
            "--domain",
            "shared,billing",
        ],
    );
    assert!(out.status.success(), "add app failed: {out:?}");
    build_against_this_checkout(&root);

    let output = cargo_in_generated(&root, &["build", "-p", "billing"]);

    assert!(
        output.status.success(),
        "the app with two domains failed to build:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn the_mount_lists_of_an_app_added_with_two_domains_are_empty() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(
        &root,
        &["--surfaces", "api,sync", "--domain", "shared,billing"],
    );
    assert!(out.status.success(), "add app failed: {out:?}");

    let lib = read(&root.join("apps/billing/src/lib.rs"));
    for list in [
        "mount_actions! {}",
        "mount_slices! {}",
        "mount_projections! {}",
    ] {
        assert!(
            lib.contains(&format!("fundamental::{list}\n")),
            "{list}: {lib}"
        );
    }
}

#[test]
fn the_comments_of_an_app_added_with_two_domains_name_each_by_its_package() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(&root, &["--surfaces", "api", "--domain", "shared,billing"]);
    assert!(out.status.success(), "add app failed: {out:?}");

    let lib = read(&root.join("apps/billing/src/lib.rs"));
    assert!(
        lib.contains(
            "// List each `domain_shared::<Action>` or `domain_billing::<Action>` this API serves."
        ),
        "{lib}"
    );
}

#[test]
fn an_app_added_with_one_of_two_domains_depends_on_that_one_alone() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(&root, &["--surfaces", "worker", "--domain", "billing"]);
    assert!(out.status.success(), "add app failed: {out:?}");

    let dependencies = dependencies_of(&root, "apps/billing/Cargo.toml");
    assert!(
        dependencies.contains_key("domain_billing"),
        "{dependencies}"
    );
    assert!(
        !dependencies.contains_key("domain_shared"),
        "{dependencies}"
    );
}

#[test]
fn the_review_of_an_app_added_with_two_domains_lists_them() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(
        &root,
        &["--surfaces", "worker", "--domain", "shared,billing"],
    );
    assert!(out.status.success(), "add app failed: {out:?}");

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("domains   domain_shared, domain_billing"),
        "{stdout}"
    );
}

#[test]
fn an_app_added_with_a_domain_named_twice_depends_on_it_once() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(
        &root,
        &["--surfaces", "worker", "--domain", "shared,billing,shared"],
    );
    assert!(out.status.success(), "add app failed: {out:?}");

    let app_toml = read(&root.join("apps/billing/Cargo.toml"));
    assert_eq!(
        app_toml.matches("domain_shared = ").count(),
        1,
        "{app_toml}"
    );
}

#[test]
fn an_app_added_with_spaces_around_its_domain_names_depends_on_each() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(
        &root,
        &["--surfaces", "worker", "--domain", "shared, billing"],
    );
    assert!(out.status.success(), "add app failed: {out:?}");

    let dependencies = dependencies_of(&root, "apps/billing/Cargo.toml");
    for package in ["domain_shared", "domain_billing"] {
        assert!(
            dependencies.contains_key(package),
            "{package}: {dependencies}"
        );
    }
}

#[test]
fn an_app_added_with_an_empty_item_in_its_domain_list_is_refused() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(&root, &["--surfaces", "worker", "--domain", "shared,"]);

    assert!(!out.status.success(), "an empty name is no domain");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[CLI_087]"), "{stderr}");
    assert!(
        !root.join("apps/billing").exists(),
        "nothing is written when refused"
    );
}

#[test]
fn an_unattended_add_app_among_two_domains_fails_listing_them() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(&root, &["--surfaces", "worker"]);

    assert!(
        !out.status.success(),
        "two domains must not be guessed between"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[CLI_053]: several domain crates (billing, shared)"),
        "{stderr}"
    );
    assert!(
        !root.join("apps/billing").exists(),
        "nothing is written when refused"
    );
}

#[test]
fn an_app_added_with_a_domain_the_project_lacks_is_refused() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(&root, &["--surfaces", "worker", "--domain", "shared,stock"]);

    assert!(!out.status.success(), "`stock` is no domain of the project");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[CLI_087]: no domain named `stock`"),
        "{stderr}"
    );
    assert!(stderr.contains("billing, shared"), "{stderr}");
    assert!(
        !root.join("apps/billing").exists(),
        "nothing is written when refused"
    );
}

/// What `fun add surface web --domain shared,billing` answers in the project at `root`.
fn add_web_surface_with(root: &Path, domains: &str) -> Output {
    fun_in(root, &["add", "surface", "web", "--domain", domains])
}

#[test]
fn the_islands_crate_of_a_web_surface_added_with_two_domains_depends_on_each() {
    let (_tmp, root) = two_domain_project();
    let out = add_web_surface_with(&root, "shared,billing");
    assert!(out.status.success(), "add surface failed: {out:?}");

    let dependencies = dependencies_of(&root, "apps/main/islands/Cargo.toml");
    for package in ["domain_shared", "domain_billing"] {
        assert_eq!(
            dependencies[package]["workspace"].as_bool(),
            Some(true),
            "{package}: {dependencies}"
        );
    }
}

#[test]
fn the_islands_entry_of_a_web_surface_added_with_two_domains_links_each() {
    let (_tmp, root) = two_domain_project();
    let out = add_web_surface_with(&root, "shared,billing");
    assert!(out.status.success(), "add surface failed: {out:?}");

    let islands = read(&root.join("apps/main/islands/src/lib.rs"));
    assert!(
        islands.contains("use domain_shared as _;\nuse domain_billing as _;\n"),
        "{islands}"
    );
}

#[test]
fn the_feature_hint_for_a_web_surface_added_with_two_domains_names_each() {
    let (_tmp, root) = two_domain_project();
    let out = add_web_surface_with(&root, "shared,billing");
    assert!(out.status.success(), "add surface failed: {out:?}");

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"domain_shared/server\", \"domain_billing/server\""),
        "{stdout}"
    );
}

#[test]
fn an_unattended_web_surface_among_two_domains_fails_listing_them() {
    let (_tmp, root) = two_domain_project();
    let out = fun_in(&root, &["add", "surface", "web"]);

    assert!(
        !out.status.success(),
        "two domains must not be guessed between"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[CLI_053]: several domain crates (billing, shared)"),
        "{stderr}"
    );
}

#[test]
fn a_web_surface_refused_for_want_of_a_domain_leaves_fun_toml_as_it_was() {
    let (_tmp, root) = two_domain_project();
    let before = read(&root.join("fun.toml"));

    let out = fun_in(&root, &["add", "surface", "web", "--tailwind"]);

    assert!(!out.status.success(), "refused: {out:?}");
    assert_eq!(read(&root.join("fun.toml")), before);
}

#[test]
fn a_web_surface_refused_for_want_of_a_domain_is_added_once_the_domains_are_named() {
    let (_tmp, root) = two_domain_project();
    let refused = fun_in(&root, &["add", "surface", "web"]);
    assert!(!refused.status.success(), "refused: {refused:?}");

    let out = add_web_surface_with(&root, "shared,billing");

    assert!(out.status.success(), "add surface failed: {out:?}");
    assert!(root.join("apps/main/islands/Cargo.toml").is_file());
}

#[test]
fn a_web_surface_refused_for_an_unknown_domain_leaves_fun_toml_as_it_was() {
    let (_tmp, root) = two_domain_project();
    let before = read(&root.join("fun.toml"));

    let out = add_web_surface_with(&root, "shared,stock");

    assert!(!out.status.success(), "refused: {out:?}");
    assert_eq!(read(&root.join("fun.toml")), before);
}

#[test]
fn a_web_surface_refused_for_a_domain_defining_server_differently_leaves_fun_toml_as_it_was() {
    let (_tmp, root) = two_domain_project();
    fs::write(
        root.join("domain/billing/Cargo.toml"),
        "[package]\nname = \"domain_billing\"\n\n[features]\nserver = []\n",
    )
    .unwrap();
    let before = read(&root.join("fun.toml"));

    let out = add_web_surface_with(&root, "shared,billing");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[CLI_091]"), "{stderr}");
    assert_eq!(read(&root.join("fun.toml")), before);
}

#[test]
fn a_web_surface_adds_the_server_feature_a_domain_lacks_and_reports_it() {
    let (_tmp, root) = two_domain_project();
    fs::write(
        root.join("domain/billing/Cargo.toml"),
        "[package]\nname = \"domain_billing\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();

    let out = add_web_surface_with(&root, "shared,billing");
    assert!(out.status.success(), "add surface failed: {out:?}");

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("added the `server` feature to domain_billing"),
        "{stdout}"
    );
    assert_eq!(
        features_of(&root, "domain/billing/Cargo.toml")["server"],
        toml::Value::from(vec!["fundamental/server"])
    );
}

#[test]
fn the_mount_example_for_a_web_surface_added_with_two_domains_imports_each_in_order() {
    let (_tmp, root) = two_domain_project();
    let out = add_web_surface_with(&root, "shared,billing");
    assert!(out.status.success(), "add surface failed: {out:?}");

    let stdout = String::from_utf8_lossy(&out.stdout);
    let shared = stdout.find("use domain_shared::CreateSharedThing;");
    let billing = stdout.find("use domain_billing::CreateBillingThing;");
    assert!(
        matches!((shared, billing), (Some(shared), Some(billing)) if shared < billing),
        "{stdout}"
    );
}

#[test]
fn the_mount_example_for_a_web_surface_added_with_two_domains_lists_each_bare() {
    let (_tmp, root) = two_domain_project();
    let out = add_web_surface_with(&root, "shared,billing");
    assert!(out.status.success(), "add surface failed: {out:?}");

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("fundamental::mount_actions! { CreateSharedThing, CreateBillingThing }"),
        "{stdout}"
    );
}

/// The project of [`two_domain_project`] whose workspace does not declare `billing` as a
/// dependency: a second domain added by hand as a member only.
fn two_domain_project_with_billing_undeclared() -> (TempDir, PathBuf) {
    let (tmp, root) = two_domain_project();
    rewrite(&root.join("Cargo.toml"), |text| {
        text.replacen("domain_billing = { path = \"domain/billing\" }\n", "", 1)
    });
    (tmp, root)
}

#[test]
fn an_app_added_with_two_domains_is_refused_when_the_workspace_declares_one_of_them_not() {
    let (_tmp, root) = two_domain_project_with_billing_undeclared();
    let out = add_billing_with(&root, &["--surfaces", "api", "--domain", "shared,billing"]);

    assert!(!out.status.success(), "billing has no name of its own");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[CLI_089]: the domain crate `domain_billing`")
            && stderr.contains("domain_billing = { path = \"domain/billing\" }"),
        "{stderr}"
    );
    assert!(
        !root.join("apps/billing").exists(),
        "nothing is written when refused"
    );
}

#[test]
fn a_web_surface_added_with_two_domains_is_refused_when_the_workspace_declares_one_of_them_not() {
    let (_tmp, root) = two_domain_project_with_billing_undeclared();
    let before = read(&root.join("fun.toml"));

    let out = add_web_surface_with(&root, "shared,billing");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[CLI_089]"), "{stderr}");
    assert_eq!(read(&root.join("fun.toml")), before);
}

#[test]
fn an_app_added_with_the_one_domain_the_workspace_does_not_declare_is_refused() {
    let (_tmp, root) = two_domain_project_with_billing_undeclared();
    let out = add_billing_with(&root, &["--surfaces", "worker", "--domain", "billing"]);

    assert!(!out.status.success(), "billing has no name of its own");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[CLI_089]: the domain crate `domain_billing`")
            && stderr.contains("domain_billing = { path = \"domain/billing\" }"),
        "{stderr}"
    );
    assert!(
        !root.join("apps/billing").exists(),
        "nothing is written when refused"
    );
}

#[test]
fn a_web_surface_added_with_the_one_domain_the_workspace_does_not_declare_is_refused() {
    let (_tmp, root) = two_domain_project_with_billing_undeclared();
    let before = read(&root.join("fun.toml"));

    let out = add_web_surface_with(&root, "billing");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[CLI_089]"), "{stderr}");
    assert_eq!(read(&root.join("fun.toml")), before);
}

#[test]
fn a_sync_surface_added_to_an_app_with_two_domains_asks_each_for_its_slices() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(&root, &["--surfaces", "api", "--domain", "shared,billing"]);
    assert!(out.status.success(), "add app failed: {out:?}");

    let out = fun_in(&root, &["add", "surface", "sync", "--app", "billing"]);
    assert!(out.status.success(), "add surface failed: {out:?}");

    let dependencies = dependencies_of(&root, "apps/billing/Cargo.toml");
    for package in ["domain_shared", "domain_billing"] {
        let features = dependencies[package]["features"].to_string();
        assert!(
            features.contains("\"sync-server\""),
            "{package}: {features}"
        );
    }
}

#[test]
fn a_sync_surface_added_to_an_app_with_two_domains_names_each_in_its_comments() {
    let (_tmp, root) = two_domain_project();
    let out = add_billing_with(&root, &["--surfaces", "api", "--domain", "shared,billing"]);
    assert!(out.status.success(), "add app failed: {out:?}");

    let out = fun_in(&root, &["add", "surface", "sync", "--app", "billing"]);
    assert!(out.status.success(), "add surface failed: {out:?}");

    let lib = read(&root.join("apps/billing/src/lib.rs"));
    assert!(
        lib.contains("`domain_shared::slices::<Slice>` or `domain_billing::slices::<Slice>`"),
        "{lib}"
    );
}

#[test]
fn a_domain_flag_given_to_a_surface_other_than_web_is_reported_as_ignored() {
    let (_tmp, root) = two_domain_project();
    let out = fun_in(&root, &["add", "surface", "sync", "--domain", "billing"]);
    assert!(out.status.success(), "add surface failed: {out:?}");

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("`--domain` is ignored") && stdout.contains("the sync surface uses"),
        "{stdout}"
    );
}

#[test]
fn a_web_surface_added_with_a_domain_the_project_lacks_is_refused() {
    let (_tmp, root) = two_domain_project();
    let out = add_web_surface_with(&root, "shared,stock");

    assert!(!out.status.success(), "`stock` is no domain of the project");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[CLI_087]: no domain named `stock`"),
        "{stderr}"
    );
    assert!(
        !root.join("apps/main/islands").exists(),
        "no islands crate is written"
    );
}

/// A new domain-only project `acme` with a bare domain, and `fun add app main --surfaces
/// <surfaces> --yes` run in it.
fn app_added_beside_a_bare_domain(surfaces: &str) -> (TempDir, PathBuf, Output) {
    let (tmp, root) = bare_acme(&[]);
    let out = fun_in(
        &root,
        &["add", "app", "main", "--surfaces", surfaces, "--yes"],
    );
    (tmp, root, out)
}

#[test]
fn an_app_added_beside_a_bare_domain_gives_it_the_server_feature() {
    let (_tmp, root, out) = app_added_beside_a_bare_domain("worker");
    assert!(out.status.success(), "add app failed: {out:?}");

    assert_eq!(
        features_of(&root, "domain/acme/Cargo.toml")["server"],
        toml::Value::from(vec!["fundamental/server"])
    );
}

#[test]
fn an_app_added_beside_a_bare_domain_reports_each_addition() {
    let (_tmp, _root, out) = app_added_beside_a_bare_domain("worker");

    let stdout = String::from_utf8_lossy(&out.stdout);
    for addition in [
        "added the `fundamental` dependency to domain_acme",
        "added the `server` feature to domain_acme",
    ] {
        assert!(stdout.contains(addition), "{addition}: {stdout}");
    }
}

#[test]
fn a_syncing_web_app_added_beside_a_bare_domain_gives_it_each_sync_feature() {
    let (_tmp, root, out) = app_added_beside_a_bare_domain("web,sync");
    assert!(out.status.success(), "add app failed: {out:?}");

    let features = features_of(&root, "domain/acme/Cargo.toml");
    for feature in ["server", "sync", "device", "sync-server"] {
        assert!(features.contains_key(feature), "{feature}: {features:?}");
    }
}

#[test]
fn an_app_added_beside_a_domain_that_has_its_features_adds_nothing() {
    let (_tmp, root) = worker_project();

    let out = fun_in(
        &root,
        &["add", "app", "billing", "--surfaces", "worker", "--yes"],
    );

    assert!(out.status.success(), "add app failed: {out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("added the"), "{stdout}");
}

/// A bare domain `acme` that defines `server` without the framework's server, and the refused
/// `fun add app main` run beside it.
fn app_refused_beside_a_hand_defined_server() -> (TempDir, PathBuf, Output) {
    let (tmp, root) = bare_acme(&[]);
    rewrite(&root.join("domain/acme/Cargo.toml"), |text| {
        format!("{text}\n[features]\nserver = []\n")
    });
    let out = fun_in(
        &root,
        &["add", "app", "main", "--surfaces", "worker", "--yes"],
    );
    (tmp, root, out)
}

#[test]
fn an_app_is_refused_beside_a_domain_that_defines_server_differently() {
    let (_tmp, _root, out) = app_refused_beside_a_hand_defined_server();

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(
            "error[CLI_091]: the domain crate `domain_acme` defines its `server` feature differently — it must list \"fundamental/server\""
        ),
        "{stderr}"
    );
}

#[test]
fn a_refused_app_leaves_the_domain_and_writes_no_app() {
    let (_tmp, root, _out) = app_refused_beside_a_hand_defined_server();

    assert!(!root.join("apps").exists());
    assert_eq!(
        features_of(&root, "domain/acme/Cargo.toml")["server"],
        toml::Value::Array(Vec::new())
    );
}

/// Each `--with` choice alone, then all together, each in a project with a worker app: the
/// workspace builds clean under clippy.
#[test]
fn each_with_choice_alone_and_all_together_builds() {
    for with in [
        "none",
        "models",
        "actions",
        "slices",
        "events",
        "authz",
        "messages",
        "models,actions,slices,events,authz,messages",
    ] {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("withproof");
        run_new(
            "withproof",
            &root,
            &["--surfaces", "worker", "--db", "sql", "--with", with],
        );
        build_against_this_checkout(&root);

        let output =
            cargo_in_generated(&root, &["clippy", "--all-targets", "--", "-D", "warnings"]);

        assert!(
            output.status.success(),
            "the project made `--with {with}` is not clippy-clean:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// The workspace under `root`, holding the bare domain `acme` and no app, builds clean under
/// clippy.
fn assert_bare_domain_builds(root: &Path) {
    assert_bare(root);
    build_against_this_checkout(root);

    let output = cargo_in_generated(root, &["clippy", "--all-targets", "--", "-D", "warnings"]);

    assert!(
        output.status.success(),
        "the bare domain is not clippy-clean:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A domain made unattended with no app and no `--with` is bare, and builds.
#[test]
fn a_domain_made_unattended_without_with_builds() {
    let (_tmp, root) = bare_acme(&[]);

    assert_bare_domain_builds(&root);
}

/// A domain made with `--with none` and no app is bare, and builds.
#[test]
fn a_domain_made_with_none_builds() {
    let (_tmp, root) = bare_acme(&["--with", "none"]);

    assert_bare_domain_builds(&root);
}

/// A bare domain, then an app added beside it, which gives the domain the features it asks for.
#[test]
fn an_app_added_beside_a_bare_domain_builds() {
    let (_tmp, root, out) = app_added_beside_a_bare_domain("worker");
    assert!(out.status.success(), "add app failed: {out:?}");
    build_against_this_checkout(&root);

    let output = cargo_in_generated(&root, &["build"]);

    assert!(
        output.status.success(),
        "the app added beside a bare domain failed to build:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A web and worker project: the sample message lives in the domain's `events` module, the
/// handler in the app, and the workspace builds clean under clippy, with the domain still
/// compiling for the browser.
#[test]
fn a_worker_project_with_its_sample_message_in_the_domain_builds_clean() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("eventproof");
    run_new("eventproof", &root, &["--surfaces", "web,worker"]);
    assert!(root.join("domain/eventproof/src/events/hello.rs").is_file());
    build_against_this_checkout(&root);

    let clippy = cargo_in_generated(&root, &["clippy", "--all-targets", "--", "-D", "warnings"]);
    assert!(
        clippy.status.success(),
        "the web and worker project is not clippy-clean:\n{}",
        String::from_utf8_lossy(&clippy.stderr)
    );
    let browser = cargo_in_generated(
        &root,
        &[
            "check",
            "-p",
            "domain_eventproof",
            "--target",
            "wasm32-unknown-unknown",
        ],
    );
    assert!(
        browser.status.success(),
        "the domain with events must still compile for the browser:\n{}",
        String::from_utf8_lossy(&browser.stderr)
    );
}

/// A domain made `--with authz` builds clean under clippy with its authorization schema on.
#[test]
fn a_domain_made_with_authz_builds_with_its_schema_on() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    run_new("acme", &root, &["--with", "authz"]);
    build_against_this_checkout(&root);

    let clippy = cargo_in_generated(
        &root,
        &[
            "clippy",
            "--all-targets",
            "--features",
            "authz",
            "--",
            "-D",
            "warnings",
        ],
    );
    assert!(
        clippy.status.success(),
        "the domain with authz is not clippy-clean:\n{}",
        String::from_utf8_lossy(&clippy.stderr)
    );
}

/// A domain made `--with events` builds clean under clippy with its messaging on, and compiles
/// for the browser, where it is off.
#[test]
fn a_domain_made_with_events_builds_and_compiles_for_the_browser() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    run_new("acme", &root, &["--with", "events"]);
    build_against_this_checkout(&root);

    let clippy = cargo_in_generated(
        &root,
        &[
            "clippy",
            "--all-targets",
            "--features",
            "events",
            "--",
            "-D",
            "warnings",
        ],
    );
    assert!(
        clippy.status.success(),
        "the domain with events is not clippy-clean:\n{}",
        String::from_utf8_lossy(&clippy.stderr)
    );
    let browser = cargo_in_generated(
        &root,
        &[
            "check",
            "-p",
            "domain_acme",
            "--target",
            "wasm32-unknown-unknown",
        ],
    );
    assert!(
        browser.status.success(),
        "the domain with events must compile for the browser:\n{}",
        String::from_utf8_lossy(&browser.stderr)
    );
}

/// Git's trimmed output for `args` in `dir`, which must succeed, read from that directory's
/// repository alone: a hook's `GIT_DIR` and kin are cleared, and the identity is given.
fn git_in(dir: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    command
        .current_dir(dir)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(args);
    for variable in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_PREFIX",
    ] {
        command.env_remove(variable);
    }
    let out = command.output().expect("spawn git");
    assert!(out.status.success(), "git {args:?} failed: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// `fun new acme <root> --yes --verbose` run unattended, whatever its outcome.
fn new_into(root: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("RUST_LOG")
        .args(["--verbose", "new", "acme"])
        .arg(root)
        .arg("--yes")
        .output()
        .expect("spawn fun")
}

#[test]
fn an_empty_existing_folder_is_scaffolded_and_made_a_repository() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    fs::create_dir(&root).expect("create the empty folder");

    let out = new_into(&root);

    assert!(out.status.success(), "{out:?}");
    assert!(root.join("fun.toml").is_file());
    assert!(root.join("domain/acme/src/lib.rs").is_file());
    assert!(root.join(".git").is_dir(), "git init must run");
}

#[test]
fn an_empty_existing_folder_logs_that_git_init_ran() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    fs::create_dir(&root).expect("create the empty folder");

    let out = new_into(&root);

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("the project is in no git repository; running git init")
            && stderr.contains("git init ran"),
        "{stderr}"
    );
}

/// A git repository at `<tmp>/acme` holding one commit of an unrelated `notes.txt`.
fn existing_repository() -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    fs::create_dir(&root).expect("create the repository folder");
    git_in(&root, &["init", "--quiet"]);
    fs::write(root.join("notes.txt"), "mine\n").expect("write notes.txt");
    git_in(&root, &["add", "notes.txt"]);
    git_in(&root, &["commit", "--quiet", "-m", "notes"]);
    (tmp, root)
}

#[test]
fn an_existing_repository_is_scaffolded_beside_its_files() {
    let (_tmp, root) = existing_repository();

    let out = new_into(&root);

    assert!(out.status.success(), "{out:?}");
    assert!(root.join("fun.toml").is_file());
    assert!(root.join("domain/acme/src/lib.rs").is_file());
    assert_eq!(read(&root.join("notes.txt")), "mine\n");
}

#[test]
fn an_existing_repository_keeps_its_history() {
    let (_tmp, root) = existing_repository();
    let head = git_in(&root, &["rev-parse", "HEAD"]);

    let out = new_into(&root);

    assert!(out.status.success(), "{out:?}");
    assert_eq!(git_in(&root, &["rev-parse", "HEAD"]), head);
    assert_eq!(git_in(&root, &["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn an_existing_repository_logs_that_git_init_was_skipped() {
    let (_tmp, root) = existing_repository();

    let out = new_into(&root);

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("git init skipped: the project is inside a git work tree already"),
        "{stderr}"
    );
}

#[test]
fn a_folder_inside_a_work_tree_gets_no_nested_repository() {
    let (_tmp, repository) = existing_repository();
    let root = repository.join("project");

    let out = new_into(&root);

    assert!(out.status.success(), "{out:?}");
    assert!(root.join("fun.toml").is_file());
    assert!(!root.join(".git").exists(), "no nested repository");
}

/// `fun new` run into an empty folder that holds an existing `fun.toml` and `README.md`.
fn refused_over_existing_files() -> (TempDir, PathBuf, Output) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    fs::create_dir(&root).expect("create the folder");
    fs::write(root.join("fun.toml"), "# mine\n").expect("write fun.toml");
    fs::write(root.join("README.md"), "# mine\n").expect("write README.md");
    let out = new_into(&root);
    (tmp, root, out)
}

#[test]
fn an_existing_scaffold_file_fails_the_run_as_cli_105() {
    let (_tmp, _root, out) = refused_over_existing_files();

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[CLI_105]:"), "{stderr}");
}

#[test]
fn an_existing_scaffold_file_is_refused_naming_every_conflict() {
    let (_tmp, root, out) = refused_over_existing_files();

    let stderr = String::from_utf8_lossy(&out.stderr);
    let conflicts = format!(
        "{}, {} already exist; a scaffold never overwrites a file. Move them aside and run it again",
        root.join("fun.toml").display(),
        root.join("README.md").display()
    );
    assert!(stderr.contains(&conflicts), "{stderr}");
}

#[test]
fn an_existing_scaffold_file_scaffolds_nothing() {
    let (_tmp, root, _out) = refused_over_existing_files();

    let mut entries = fs::read_dir(&root)
        .expect("read the folder")
        .map(|entry| entry.expect("an entry").file_name())
        .collect::<Vec<_>>();
    entries.sort();
    assert_eq!(entries, ["README.md", "fun.toml"]);
    assert_eq!(read(&root.join("fun.toml")), "# mine\n");
}

#[test]
fn a_missing_path_is_created_and_made_a_repository() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("nested").join("acme");

    let out = new_into(&root);

    assert!(out.status.success(), "{out:?}");
    assert!(root.join("fun.toml").is_file());
    assert!(root.join(".git").is_dir(), "git init must run");
}

/// `fun new acme <root> --yes --verbose` run unattended with `path` as its whole `PATH`, so the
/// only `git` it finds is one placed there.
fn new_into_with_path(root: &Path, path: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fun"))
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("RUST_LOG")
        .env("PATH", path)
        .args(["--verbose", "new", "acme"])
        .arg(root)
        .arg("--yes")
        .output()
        .expect("spawn fun")
}

/// A directory holding a `git` that answers `rev-parse` and `init` with the given shell lines,
/// and fails anything else.
#[cfg(unix)]
fn fake_git(tmp: &TempDir, rev_parse: &str, init: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let bin = tmp.path().join("bin");
    fs::create_dir(&bin).expect("create the bin directory");
    let git = bin.join("git");
    fs::write(
        &git,
        format!(
            "#!/bin/sh\ncase \"$1\" in\n  rev-parse) {rev_parse} ;;\n  init) {init} ;;\n  *) exit 2 ;;\nesac\n"
        ),
    )
    .expect("write the fake git");
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).expect("make the fake git run");
    bin
}

/// Git's answer outside any repository, as `rev-parse` gives it.
#[cfg(unix)]
const NOT_A_REPOSITORY: &str =
    "echo 'fatal: not a git repository (or any of the parent directories): .git' >&2; exit 128";

#[test]
fn a_missing_git_is_logged_and_the_project_is_still_scaffolded() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    let empty = tmp.path().join("empty");
    fs::create_dir(&empty).expect("create the empty PATH directory");

    let out = new_into_with_path(&root, &empty);

    assert!(out.status.success(), "{out:?}");
    assert!(root.join("fun.toml").is_file());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("WARN") && stderr.contains("git not available; skipping repository init"),
        "{stderr}"
    );
}

#[cfg(unix)]
#[test]
fn a_failing_git_init_is_logged_with_gits_stderr() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    let bin = fake_git(
        &tmp,
        NOT_A_REPOSITORY,
        "echo 'fatal: cannot mkdir .git: Permission denied' >&2; exit 1",
    );

    let out = new_into_with_path(&root, &bin);

    assert!(out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("git init failed; skipping")
            && stderr.contains("fatal: cannot mkdir .git: Permission denied"),
        "{stderr}"
    );
}

#[cfg(unix)]
#[test]
fn a_repository_git_declines_to_read_gets_no_nested_repository() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    let bin = fake_git(
        &tmp,
        "echo \"fatal: detected dubious ownership in repository at '/srv/acme'\" >&2; exit 128",
        "echo 'Initialized empty Git repository'",
    );

    let out = new_into_with_path(&root, &bin);

    assert!(out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains(
            "git could not tell whether the project is inside a git work tree; skipping git init"
        ) && stderr.contains("detected dubious ownership"),
        "{stderr}"
    );
    assert!(!stderr.contains("git init ran"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn a_git_directory_that_is_no_work_tree_gets_a_repository() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("acme");
    let bin = fake_git(
        &tmp,
        "echo false",
        "echo 'Initialized empty Git repository'",
    );

    let out = new_into_with_path(&root, &bin);

    assert!(out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("the project is in a git directory, not a work tree; running git init")
            && stderr.contains("git init ran"),
        "{stderr}"
    );
}
