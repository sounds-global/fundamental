//! `fun generate` and `fun seed` discovery, driven through the binary against `fun new` projects.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use fundamental_db::migration::{Lints, MigrationConfig, MigrationGuard};
use fundamental_db_migrator::MigrateRunner;
use fundamental_jobs::JOBS_MIGRATIONS;
use fundamental_test_containers::sql::SqlSchema;
use tempfile::TempDir;

mod common;
use common::{SINGLE, cargo_in_generated, fun_in_generated, manifest_text, single_domain_project};

fn new_project(name: &str, extra: &[&str]) -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join(name);
    let mut args = vec!["new", name];
    args.push(root.to_str().unwrap());
    args.extend_from_slice(extra);
    let status = Command::new(env!("CARGO_BIN_EXE_fun"))
        .args(&args)
        .status()
        .expect("spawn fun new");
    assert!(status.success(), "`fun new` failed: {status:?}");
    (tmp, root)
}

fn run_in(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fun"))
        .args(args)
        // Offline: a generated project's `fundamental` is an https git dependency cargo would fetch.
        .env("CARGO_NET_OFFLINE", "true")
        .current_dir(root)
        .output()
        .expect("spawn fun")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn assert_cargo_check(root: &Path, args: &[&str], what: &str) {
    let out = cargo_in_generated(root, args);
    assert!(
        out.status.success(),
        "the generated domain must compile for {what}:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The domain `Cargo.toml` declares `engine` forwarding the umbrella's own, listed by `server`.
fn assert_engine_capability(cargo: &str, engine: &str) {
    assert!(
        cargo.contains(&format!("{engine} = [\"fundamental/{engine}\"]")),
        "no `{engine}` capability feature: {cargo}"
    );
    let server = cargo
        .lines()
        .find(|l| l.starts_with("server = "))
        .unwrap_or_else(|| panic!("no `server` feature line: {cargo}"));
    assert!(
        server.contains(&format!("\"{engine}\"")),
        "`server` does not imply `{engine}`: {server}"
    );
}

fn find_with_suffix(dir: &Path, suffix: &str) -> PathBuf {
    let matches: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(suffix))
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "expected one {suffix} in {dir:?}, got {matches:?}"
    );
    matches[0].clone()
}

#[test]
fn generate_action_writes_dtos_handler_and_reexports() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let out = run_in(&root, &["generate", "action", "greet"]);
    assert!(out.status.success(), "generate action failed: {out:?}");

    let action = read(&root.join("domain/acme/src/actions/greet.rs"));
    assert!(action.contains("pub struct GreetRequest {"), "{action}");
    assert!(action.contains("pub struct GreetResponse {"), "{action}");
    assert!(!action.contains("#[cfg"), "{action}");
    assert!(
        action.contains("use fundamental::{action, AnyError};"),
        "{action}"
    );
    assert!(
        action.contains("#[action(POST, \"/api/greet\", reactive)]"),
        "{action}"
    );
    assert!(action.contains("pub async fn greet("), "{action}");

    let actions_mod = read(&root.join("domain/acme/src/actions/mod.rs"));
    assert!(actions_mod.contains("mod greet;"), "{actions_mod}");
    assert!(actions_mod.contains("pub use greet::*;"), "{actions_mod}");
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(lib.contains("pub mod actions;"), "{lib}");
    assert!(lib.contains("pub use actions::*;"), "{lib}");

    assert!(
        read(&root.join("domain/acme/Cargo.toml")).contains("serde"),
        "serde dep missing"
    );
}

/// A domain-only project with a second domain crate at `domain/billing`, beside `domain/acme`.
fn several_domains_project() -> (TempDir, PathBuf) {
    let (tmp, root) = new_project("acme", &["--yes"]);
    let billing = root.join("domain/billing");
    fs::create_dir_all(billing.join("src")).unwrap();
    fs::write(
        billing.join("Cargo.toml"),
        "[package]\nname = \"domain_billing\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n",
    )
    .unwrap();
    fs::write(billing.join("src/lib.rs"), "").unwrap();
    (tmp, root)
}

#[test]
fn generate_action_writes_into_the_domain_named_by_the_flag() {
    let (_tmp, root) = several_domains_project();

    let out = run_in(
        &root,
        &["generate", "action", "greet", "--domain", "billing"],
    );
    assert!(out.status.success(), "generate action failed: {out:?}");

    assert!(root.join("domain/billing/src/actions/greet.rs").is_file());
    assert!(!root.join("domain/acme/src/actions/greet.rs").exists());
}

#[test]
fn generate_slice_writes_into_the_domain_named_by_the_flag() {
    let (_tmp, root) = several_domains_project();

    let out = run_in(&root, &["generate", "slice", "mine", "--domain", "acme"]);
    assert!(out.status.success(), "generate slice failed: {out:?}");

    assert!(root.join("domain/acme/src/slices/mine.rs").is_file());
    assert!(!root.join("domain/billing/src/slices").exists());
}

#[test]
fn generate_model_writes_into_the_domain_named_by_the_flag() {
    let (_tmp, root) = several_domains_project();

    let out = run_in(&root, &["generate", "model", "Post", "--domain", "acme"]);
    assert!(out.status.success(), "generate model failed: {out:?}");

    assert!(root.join("domain/acme/src/models/post.rs").is_file());
    assert!(!root.join("domain/billing/src/models").exists());
}

/// `fun generate <kind> <name> --crate domain` is a usage error that writes no `written` file.
fn assert_refuses_the_removed_crate_flag(kind: &str, name: &str, written: &str) {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let out = run_in(&root, &["generate", kind, name, "--crate", "domain"]);

    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("--crate"), "{stderr}");
    assert!(!root.join("domain/acme/src").join(written).exists());
}

#[test]
fn generate_model_refuses_the_removed_crate_flag() {
    assert_refuses_the_removed_crate_flag("model", "Post", "models/post.rs");
}

#[test]
fn generate_action_refuses_the_removed_crate_flag() {
    assert_refuses_the_removed_crate_flag("action", "greet", "actions/greet.rs");
}

#[test]
fn generate_slice_refuses_the_removed_crate_flag() {
    assert_refuses_the_removed_crate_flag("slice", "mine", "slices/mine.rs");
}

/// Unattended, with two domains and no `--domain`, `fun generate <kind> <name>` fails naming both and writes into neither.
fn assert_refuses_to_choose_among_several_domains(kind: &str, name: &str, written: &str) {
    let (_tmp, root) = several_domains_project();

    let out = run_in(&root, &["generate", kind, name]);

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("CLI_053"), "{stderr}");
    assert!(stderr.contains("acme, billing"), "{stderr}");
    assert!(stderr.contains("--domain <name>"), "{stderr}");
    assert!(!stderr.contains("--crate"), "{stderr}");
    for domain in ["acme", "billing"] {
        let src = root.join("domain").join(domain).join("src");
        assert!(!src.join(written).exists(), "{domain}");
    }
}

#[test]
fn an_unattended_generate_model_refuses_to_choose_among_several_domains() {
    assert_refuses_to_choose_among_several_domains("model", "Post", "models/post.rs");
}

#[test]
fn an_unattended_generate_action_refuses_to_choose_among_several_domains() {
    assert_refuses_to_choose_among_several_domains("action", "greet", "actions/greet.rs");
}

#[test]
fn an_unattended_generate_slice_refuses_to_choose_among_several_domains() {
    assert_refuses_to_choose_among_several_domains("slice", "mine", "slices/mine.rs");
}

#[test]
fn generate_refuses_a_domain_flag_naming_no_domain() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let out = run_in(&root, &["generate", "action", "greet", "--domain", "typo"]);

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("CLI_087"), "{stderr}");
    assert!(stderr.contains("no domain named `typo`"), "{stderr}");
    assert!(!stderr.contains("several domain crates"), "{stderr}");
    assert!(root.join("domain/acme/src").is_dir());
    assert!(!root.join("domain/acme/src/actions/greet.rs").exists());
}

/// The domain `acme` as an older `fun new` wrote it: a gated `sync` module holding a slice, and
/// no `slices` or `projections` module.
fn project_with_a_sync_module() -> (TempDir, PathBuf) {
    let (tmp, root) = new_project("acme", &["--yes", "--with", "models,actions"]);
    let src = root.join("domain/acme/src");
    fs::write(
        src.join("lib.rs"),
        "pub mod actions;\npub mod models;\n#[cfg(feature = \"sync\")]\npub mod sync;\n",
    )
    .unwrap();
    fs::create_dir_all(src.join("sync")).unwrap();
    fs::write(src.join("sync/mod.rs"), "mod old;\npub use old::*;\n").unwrap();
    fs::write(src.join("sync/old.rs"), "// an older slice\n").unwrap();
    (tmp, root)
}

#[test]
fn a_slice_generated_beside_a_sync_module_goes_into_slices() {
    let (_tmp, root) = project_with_a_sync_module();

    generated_stdout(&root, &["slice", "mine"]);

    assert!(root.join("domain/acme/src/slices/mine.rs").is_file());
    assert!(!root.join("domain/acme/src/sync/mine.rs").exists());
}

#[test]
fn a_slice_generated_beside_a_sync_module_adds_the_gated_slices_module() {
    let (_tmp, root) = project_with_a_sync_module();

    generated_stdout(&root, &["slice", "mine"]);

    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert_eq!(
        lib,
        "pub mod actions;\npub mod models;\n#[cfg(feature = \"sync\")]\npub mod sync;\n\
         #[cfg(feature = \"sync\")]\npub mod slices;\n"
    );
}

#[test]
fn a_slice_generated_beside_a_sync_module_leaves_that_module_untouched() {
    let (_tmp, root) = project_with_a_sync_module();
    let sync = root.join("domain/acme/src/sync");
    let before = snapshot(&sync);

    generated_stdout(&root, &["slice", "mine"]);

    assert_eq!(snapshot(&sync), before);
}

#[test]
fn generate_slice_writes_model_resolver_and_feature_matrix() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let out = run_in(&root, &["generate", "slice", "mine"]);
    assert!(out.status.success(), "generate slice failed: {out:?}");

    // No database wired, so the example model defaults to the YSQL shape.
    let slice = read(&root.join("domain/acme/src/slices/mine.rs"));
    assert!(
        slice.contains("#[model(offline, syncable, sql, table = \"mine\")]"),
        "{slice}"
    );
    assert!(slice.contains("#[model(owner)]"), "{slice}");
    assert!(slice.contains("#[slice(MineRow, \"mine\")]"), "{slice}");
    assert!(slice.contains("pub struct MineRow"), "{slice}");
    assert!(slice.contains("async fn mine(ctx: SliceContext"), "{slice}");
    assert!(!slice.contains("#[cfg"), "{slice}");

    let slices_mod = read(&root.join("domain/acme/src/slices/mod.rs"));
    assert!(slices_mod.contains("mod mine;"), "{slices_mod}");
    assert!(slices_mod.contains("pub use mine::*;"), "{slices_mod}");
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(
        lib.contains("#[cfg(feature = \"sync\")]\npub mod slices;\n"),
        "{lib}"
    );

    let cargo = read(&root.join("domain/acme/Cargo.toml"));
    assert!(cargo.contains("device = ["), "{cargo}");
    assert!(cargo.contains("sync-server = ["), "{cargo}");
    assert!(cargo.contains("fundamental/sync_server"), "{cargo}");
    assert!(cargo.contains("fundamental/ws_client"), "{cargo}");
    assert_engine_capability(&cargo, "sql");
}

#[test]
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
fn generate_model_into_a_domain_only_project() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let out = run_in(
        &root,
        &[
            "generate",
            "model",
            "Post",
            "-f",
            "title:String",
            "-f",
            "views:i64",
        ],
    );
    assert!(out.status.success(), "generate model failed: {out:?}");

    let model = read(&root.join("domain/acme/src/models/post.rs"));
    assert!(model.contains("use fundamental::Model;"), "{model}");
    assert!(model.contains("use uuid::Uuid;"), "{model}");
    assert!(
        model.contains(
            "#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, Model)]"
        ),
        "{model}"
    );
    assert!(model.contains("#[model(sql, table = \"post\")]"), "{model}");
    assert!(!model.contains("cfg_attr"), "{model}");
    assert!(model.contains("#[model(id)]"), "{model}");
    assert!(model.contains("pub id: Uuid,"), "{model}");
    assert!(model.contains("pub title: String,"), "{model}");
    assert!(model.contains("pub views: i64,"), "{model}");

    assert!(read(&root.join("domain/acme/src/lib.rs")).contains("pub mod models;"));
    assert!(read(&root.join("domain/acme/src/models/mod.rs")).contains("pub mod post;"));

    let cargo = read(&root.join("domain/acme/Cargo.toml"));
    assert!(cargo.contains("uuid"), "uuid dep missing: {cargo}");
    assert!(cargo.contains("\"v4\""), "uuid v4 feature missing: {cargo}");
    assert!(cargo.contains("serde"), "serde dep missing: {cargo}");
    assert_engine_capability(&cargo, "sql");

    // An empty stub, not DDL derived from the fields.
    let migrations = root.join("domain/acme/migrations/sql");
    let up_body = read(&find_with_suffix(&migrations, "_create_post.up.sql"));
    let down_body = read(&find_with_suffix(&migrations, "_create_post.down.sql"));

    for body in [&up_body, &down_body] {
        assert!(
            body.lines()
                .all(|line| line.trim().is_empty() || line.trim_start().starts_with("--")),
            "a generated migration is a comment-only stub: {body}"
        );
        assert!(!body.contains("post"), "no DDL for the model: {body}");
    }
    assert!(
        up_body.contains("PRIMARY KEY (id HASH)"),
        "the stub teaches a key that declares its sharding: {up_body}"
    );
}

#[test]
fn generate_model_routes_into_the_shared_domain_even_with_a_surface() {
    let (_tmp, root) = new_project("acme", &["--surfaces", "worker"]);

    let out = run_in(&root, &["generate", "model", "Widget", "-f", "sku:String"]);
    assert!(out.status.success(), "generate model failed: {out:?}");

    assert!(root.join("domain/acme/src/models/widget.rs").exists());
    let lib_rs = read(&root.join("domain/acme/src/lib.rs"));
    assert!(lib_rs.contains("pub mod models;"), "{lib_rs}");
    assert!(read(&root.join("domain/acme/src/models/mod.rs")).contains("pub mod widget;"));
    assert!(
        !root.join("apps/main/src/models").exists(),
        "models must route to the domain crate, not the app"
    );

    let migrations = root.join("domain/acme/migrations/sql");
    let _up = find_with_suffix(&migrations, "_create_widget.up.sql");
    let _down = find_with_suffix(&migrations, "_create_widget.down.sql");
}

/// What `fun generate <args>` printed, run in the project at `root`.
///
/// # Panics
/// If the run fails.
fn generated_stdout(root: &Path, args: &[&str]) -> String {
    let mut command = vec!["generate"];
    command.extend_from_slice(args);
    let out = run_in(root, &command);
    assert!(out.status.success(), "generate {args:?} failed: {out:?}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn a_generated_action_is_printed_by_its_path_in_the_named_domain() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let stdout = generated_stdout(&root, &["action", "greet"]);
    assert!(
        stdout.contains("domain/acme/src/actions/greet.rs"),
        "{stdout}"
    );
}

#[test]
fn a_generated_actions_mount_hint_names_the_domain_by_its_package() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let stdout = generated_stdout(&root, &["action", "greet"]);
    assert!(
        stdout.contains("use domain_acme::Greet;") && stdout.contains("mount_actions! { Greet }"),
        "{stdout}"
    );
}

#[test]
fn a_generated_slice_is_printed_by_its_path_in_the_named_domain() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let stdout = generated_stdout(&root, &["slice", "mine"]);
    assert!(
        stdout.contains("domain/acme/src/slices/mine.rs"),
        "{stdout}"
    );
}

#[test]
fn a_generated_slices_mount_hint_names_the_domain_by_its_package() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let stdout = generated_stdout(&root, &["slice", "mine"]);
    assert!(
        stdout.contains("mount_slices! { domain_acme::slices::Mine }"),
        "{stdout}"
    );
}

#[test]
fn a_generated_models_hint_names_the_domain_by_its_package() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let stdout = generated_stdout(&root, &["model", "Post", "-f", "title:String"]);
    assert!(
        stdout.contains("Generated model Post (domain_acme)"),
        "{stdout}"
    );
}

/// The single-domain project of an older `fun new`, with the model `Post` generated into it.
fn single_domain_project_with_a_model() -> (TempDir, PathBuf) {
    let (tmp, root) = single_domain_project();
    let out = run_in(&root, &["generate", "model", "Post", "-f", "title:String"]);
    assert!(out.status.success(), "generate model failed: {out:?}");
    (tmp, root)
}

#[test]
fn a_model_is_generated_into_the_single_domain_crate_of_an_older_project() {
    let (_tmp, root) = single_domain_project_with_a_model();

    assert!(root.join("domain/src/models/post.rs").exists());
}

#[test]
fn a_model_generated_into_the_single_domain_crate_is_declared_in_its_models() {
    let (_tmp, root) = single_domain_project_with_a_model();

    assert!(read(&root.join("domain/src/models/mod.rs")).contains("pub mod post;"));
}

#[test]
fn a_model_generated_into_the_single_domain_crate_brings_its_migration_there() {
    let (_tmp, root) = single_domain_project_with_a_model();

    let _up = find_with_suffix(&root.join("domain/migrations/sql"), "_create_post.up.sql");
}

#[test]
fn a_model_generated_into_the_single_domain_crate_makes_no_named_domain() {
    let (_tmp, root) = single_domain_project_with_a_model();

    assert!(!root.join("domain").join(SINGLE).exists());
}

#[test]
fn a_generated_models_hint_names_the_single_domain_crate() {
    let (_tmp, root) = single_domain_project();

    let stdout = generated_stdout(&root, &["model", "Post", "-f", "title:String"]);
    assert!(stdout.contains("Generated model Post (domain)"), "{stdout}");
}

#[test]
fn an_action_is_generated_into_the_single_domain_crate_of_an_older_project() {
    let (_tmp, root) = single_domain_project();
    generated_stdout(&root, &["action", "greet"]);

    assert!(root.join("domain/src/actions/greet.rs").exists());
}

#[test]
fn an_action_generated_into_the_single_domain_crate_makes_no_named_domain() {
    let (_tmp, root) = single_domain_project();
    generated_stdout(&root, &["action", "greet"]);

    assert!(!root.join("domain").join(SINGLE).exists());
}

#[test]
fn a_generated_action_is_printed_by_its_path_in_the_single_domain_crate() {
    let (_tmp, root) = single_domain_project();

    let stdout = generated_stdout(&root, &["action", "greet"]);
    assert!(stdout.contains("domain/src/actions/greet.rs"), "{stdout}");
}

#[test]
fn a_generated_actions_mount_hint_names_the_single_domain_crate() {
    let (_tmp, root) = single_domain_project();

    let stdout = generated_stdout(&root, &["action", "greet"]);
    assert!(
        stdout.contains("use domain::Greet;") && stdout.contains("mount_actions! { Greet }"),
        "{stdout}"
    );
}

#[test]
fn a_slice_is_generated_into_the_single_domain_crate_of_an_older_project() {
    let (_tmp, root) = single_domain_project();
    generated_stdout(&root, &["slice", "mine"]);

    assert!(root.join("domain/src/slices/mine.rs").exists());
}

#[test]
fn a_slice_generated_into_the_single_domain_crate_makes_no_named_domain() {
    let (_tmp, root) = single_domain_project();
    generated_stdout(&root, &["slice", "mine"]);

    assert!(!root.join("domain").join(SINGLE).exists());
}

#[test]
fn a_generated_slices_hint_names_the_single_domain_crate() {
    let (_tmp, root) = single_domain_project();

    let stdout = generated_stdout(&root, &["slice", "mine"]);
    assert!(
        stdout.contains("mount_slices! { domain::slices::Mine }"),
        "{stdout}"
    );
}

#[test]
fn generate_model_targets_cql() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let out = run_in(
        &root,
        &[
            "generate",
            "model",
            "Event",
            "-f",
            "payload:String",
            "--db",
            "cql",
        ],
    );
    assert!(out.status.success(), "generate model (cql) failed: {out:?}");

    let model = read(&root.join("domain/acme/src/models/event.rs"));
    assert!(
        model.contains("#[model(cql, table = \"event\")]"),
        "{model}"
    );
    assert!(!model.contains("cfg_attr"), "{model}");
    assert!(model.contains("#[model(partition_key)]"), "{model}");
    let cargo = read(&root.join("domain/acme/Cargo.toml"));
    assert_engine_capability(&cargo, "cql");

    let migrations = root.join("domain/acme/migrations/cql");
    let up = read(&find_with_suffix(&migrations, "_create_event.up.cql"));
    assert!(
        up.lines()
            .all(|line| line.trim().is_empty() || line.trim_start().starts_with("--")),
        "{up}"
    );
    assert!(
        !up.contains("payload"),
        "no DDL derived from the fields: {up}"
    );
}

#[test]
fn generate_model_rejects_a_bad_model_name() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    let out = run_in(&root, &["generate", "model", "bad-name"]);
    assert!(!out.status.success(), "a bad model name must fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_012"),
        "expected InvalidModelName: {stderr}"
    );
}

#[test]
fn generate_model_rejects_a_bad_field_spec() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    let out = run_in(&root, &["generate", "model", "Post", "-f", "title"]);
    assert!(!out.status.success(), "a bad field spec must fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_013"),
        "expected InvalidField: {stderr}"
    );
}

#[test]
fn generate_model_refuses_a_db_that_names_no_backend() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    let before = snapshot(&root);

    let out = run_in(&root, &["generate", "model", "Post", "--db", "duckdb"]);

    assert!(!out.status.success(), "an unknown --db must fail: {out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_016"),
        "expected InvalidDatabase: {stderr}"
    );
    assert!(stderr.contains("duckdb"), "names the value: {stderr}");
    assert_eq!(snapshot(&root), before, "an unknown --db wrote something");
}

#[test]
fn generate_model_outside_a_project_errors() {
    let tmp = TempDir::new().unwrap();
    let out = run_in(tmp.path(), &["generate", "model", "Post"]);
    assert!(!out.status.success(), "must fail outside a project");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_008"),
        "expected NotInProject: {stderr}"
    );
}

#[test]
fn seed_discovery_targets_the_sole_app_with_seeds() {
    let (_tmp, root) = new_project("acme", &["--surfaces", "worker"]);
    assert!(
        run_in(&root, &["add", "seeds"]).status.success(),
        "add seeds failed"
    );

    // The seeder bin does not exist, so the command fails, but the printed plan shows `-p main`.
    let out = run_in(&root, &["seed"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("-p main"),
        "expected -p main in plan: {stdout}"
    );
}

#[test]
fn seed_discovery_is_ambiguous_with_two_apps() {
    let (_tmp, root) = new_project("acme", &["--surfaces", "worker"]);
    assert!(run_in(&root, &["add", "seeds"]).status.success());
    assert!(
        run_in(&root, &["add", "app", "billing", "--surfaces", "worker"])
            .status
            .success()
    );
    assert!(
        run_in(&root, &["add", "seeds", "--app", "billing"])
            .status
            .success()
    );

    let out = run_in(&root, &["seed"]);
    assert!(!out.status.success(), "ambiguous seeds must fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_014"),
        "expected AmbiguousSeedApp: {stderr}"
    );
}

#[test]
fn generated_model_compiles_with_and_without_its_engine() {
    let (_tmp, root) = new_project("proof", &["--yes"]);

    let out = run_in(
        &root,
        &[
            "generate",
            "model",
            "Post",
            "-f",
            "title:String",
            "-f",
            "views:i64",
        ],
    );
    assert!(out.status.success(), "generate model failed: {out:?}");

    point_at_local_repo(&root);

    assert_cargo_check(
        &root,
        &["check", "-p", "domain_proof"],
        "no engine capability",
    );

    assert_cargo_check(
        &root,
        &["check", "-p", "domain_proof", "--features", "sql"],
        "the sql capability",
    );
}

/// Browser bundle, storeless host and server are the three builds a project ships.
#[test]
fn generated_domain_compiles_for_the_browser_a_storeless_host_and_a_server() {
    let (_tmp, root) = new_project("wproof", &["--yes"]);
    assert!(
        run_in(&root, &["generate", "model", "Post", "-f", "title:String"])
            .status
            .success(),
        "generate model failed"
    );
    assert!(
        run_in(&root, &["generate", "action", "greet"])
            .status
            .success(),
        "generate action failed"
    );
    point_at_local_repo(&root);

    assert_cargo_check(
        &root,
        &[
            "check",
            "-p",
            "domain_wproof",
            "--target",
            "wasm32-unknown-unknown",
        ],
        "the browser target, types only",
    );
    assert_cargo_check(
        &root,
        &["check", "-p", "domain_wproof"],
        "a host that owns no store",
    );
    assert_cargo_check(
        &root,
        &["check", "-p", "domain_wproof", "--features", "server"],
        "a server: persistence + handlers",
    );
}

/// Needs the `wasm32-unknown-unknown` target.
#[test]
fn generated_slice_domain_compiles_for_device_and_sync_server() {
    let (_tmp, root) = new_project("sproof", &["--yes"]);
    assert!(
        run_in(&root, &["generate", "slice", "mine"])
            .status
            .success(),
        "generate slice failed"
    );
    point_at_local_repo(&root);

    let device = cargo_in_generated(
        &root,
        &[
            "check",
            "-p",
            "domain_sproof",
            "--features",
            "device",
            "--target",
            "wasm32-unknown-unknown",
        ],
    );
    assert!(
        device.status.success(),
        "the generated domain must compile for a wasm device with --features device:\n{}",
        String::from_utf8_lossy(&device.stderr)
    );

    let server = cargo_in_generated(
        &root,
        &["check", "-p", "domain_sproof", "--features", "sync-server"],
    );
    assert!(
        server.status.success(),
        "the generated domain must compile with --features sync-server:\n{}",
        String::from_utf8_lossy(&server.stderr)
    );
}

#[test]
fn generated_sync_surface_app_compiles_for_each_backend() {
    for (name, extra) in [
        ("syncapp_cr", &["--surfaces", "sync", "--yes"][..]),
        (
            "syncapp_sc",
            &["--surfaces", "sync", "--db", "cql", "--yes"][..],
        ),
        (
            "syncapp_both",
            &[
                "--surfaces",
                "sync",
                "--db",
                "sql,cql",
                "--sync-store",
                "cql",
                "--yes",
            ][..],
        ),
    ] {
        let (_tmp, root) = new_project(name, extra);
        let main = read(&root.join("apps/main/src/main.rs"));
        assert!(
            main.ends_with("fn main() -> std::process::ExitCode {\n    main::app().run()\n}\n"),
            "{main}"
        );
        let lib = read(&root.join("apps/main/src/lib.rs"));
        assert!(lib.contains(".sync(register_slices)"), "{lib}");
        assert_eq!(
            lib.contains(".sync_store(fundamental::app::SyncStore::Cql)"),
            name == "syncapp_both",
            "{lib}"
        );
        point_at_local_repo(&root);
        let checked = cargo_in_generated(&root, &["check"]);
        assert!(
            checked.status.success(),
            "the generated sync surface app ({name}) failed to compile:\n{}",
            String::from_utf8_lossy(&checked.stderr)
        );
    }
}

/// What `fun names check` answers in `root`: whether it passed, and what it printed to stderr.
fn names_check(root: &Path) -> (bool, String) {
    let out = run_in(root, &["names", "check"]);
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The end of what a build printed to stderr: its errors, past the crates it compiled.
fn build_errors(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("Compiling "))
        .collect();
    lines[lines.len().saturating_sub(60)..].join("\n")
}

/// Replaces `from` with `to` in the file at `path`, which must hold it.
fn replace_in(path: &Path, from: &str, to: &str) {
    let text = read(path);
    assert!(
        text.contains(from),
        "no `{from}` in {}: {text}",
        path.display()
    );
    fs::write(path, text.replace(from, to)).unwrap();
}

/// Runs `fun build` in the generated project at `root`, which must succeed.
fn fun_build(root: &Path) {
    let built = fun_in_generated(root, &["build"])
        .output()
        .expect("spawn fun build");
    assert!(
        built.status.success(),
        "`fun build` failed:\n{}",
        build_errors(&built.stderr)
    );
}

#[test]
fn a_new_app_has_a_names_file_that_passes_the_check_until_it_mounts_a_name() {
    let (_tmp, root) = new_project("acme", &["--surfaces", "sync", "--yes"]);

    let names = read(&root.join("apps/main/names.lock"));
    assert!(
        names.starts_with("# The stored names this app mounts")
            && names.lines().all(|line| line.starts_with('#')),
        "{names}"
    );
    assert!(
        read(&root.join("README.md")).contains("Run `fun names check` beside your tests"),
        "the project's README names the check"
    );
    let (passed, stderr) = names_check(&root);
    assert!(passed, "a new project passes the check: {stderr}");

    generated_stdout(&root, &["slice", "mine", "--app", "main"]);

    let (passed, stderr) = names_check(&root);
    assert!(!passed, "`mine` is mounted and not recorded");
    assert!(stderr.contains("CLI_107"), "{stderr}");
    assert_eq!(
        read(&root.join("apps/main/names.lock")),
        names,
        "the check writes nothing"
    );
}

/// The names file through the `fun` binary and a plain `cargo build`. The project is named as
/// the sync app of `generated_sync_surface_app_compiles_for_each_backend`, to build where it
/// does.
#[test]
fn a_generated_app_builds_until_a_recorded_name_vanishes_and_again_once_pinned_or_retired() {
    let (_tmp, root) = new_project("syncapp_cr", &["--surfaces", "sync", "--yes"]);
    generated_stdout(&root, &["slice", "mine", "--app", "main"]);
    point_at_local_repo(&root);
    let names = root.join("apps/main/names.lock");
    let slice = root.join("domain/syncapp_cr/src/slices/mine.rs");
    let lib = root.join("apps/main/src/lib.rs");
    let build = || cargo_in_generated(&root, &["build", "-p", "main"]);

    // `fun build` records the name the app now mounts, then builds.
    fun_build(&root);
    assert!(read(&names).ends_with("\nslice mine\n"), "{}", read(&names));
    let (passed, stderr) = names_check(&root);
    assert!(passed, "the recorded file passes the check: {stderr}");

    // Renamed: the recorded name is gone from the code, and a plain build says so.
    replace_in(&slice, "#[slice(MineRow, \"mine\")]", "#[slice(MineRow)]");
    replace_in(&slice, "pub async fn mine(", "pub async fn ours(");
    replace_in(&lib, "slices::Mine }", "slices::Ours }");
    let renamed = build();
    let stderr = build_errors(&renamed.stderr);
    assert!(
        !renamed.status.success(),
        "a vanished name must fail the build"
    );
    assert!(
        stderr.contains("the slice `mine` is recorded in names.lock"),
        "{stderr}"
    );
    assert!(stderr.contains("`name = \"mine\"`"), "{stderr}");
    assert!(stderr.contains("retired = [\"mine\"]"), "{stderr}");

    // Pinned: the renamed function keeps the stored name.
    replace_in(
        &slice,
        "#[slice(MineRow)]",
        "#[slice(MineRow, name = \"mine\")]",
    );
    let pinned = build();
    assert!(
        pinned.status.success(),
        "a pinned name builds:\n{}",
        build_errors(&pinned.stderr)
    );

    // Retired instead: the old name is listed as gone, and the new, unrecorded one builds.
    replace_in(
        &slice,
        "#[slice(MineRow, name = \"mine\")]",
        "#[slice(MineRow)]",
    );
    replace_in(
        &lib,
        "slices::Ours }",
        "slices::Ours, retired = [\"mine\"] }",
    );
    let retired = build();
    assert!(
        retired.status.success(),
        "a retired name builds:\n{}",
        build_errors(&retired.stderr)
    );

    // The new name is not recorded yet, which the check refuses.
    let (passed, stderr) = names_check(&root);
    assert!(!passed, "`ours` is mounted and not recorded");
    assert!(stderr.contains("CLI_107"), "{stderr}");
}

/// The variable the `commands` binary of [`JOB_COMMANDS`] reads its database URL from.
const DATABASE_URL_VAR: &str = "JOBS_DATABASE_URL";

/// The variable the `commands` binary of [`JOB_COMMANDS`] reads its schema from.
const DATABASE_SCHEMA_VAR: &str = "JOBS_DATABASE_SCHEMA";

/// The `commands` binary of the app `main`: one mounted `#[job]` and the framework's
/// `jobs:<name>`, over the database the test names in the variables `@DATABASE_URL_VAR@` and
/// `@DATABASE_SCHEMA_VAR@` stand for, which [`job_commands`] fills in.
const JOB_COMMANDS: &str = r#"//! `main`'s commands: `fun run jobs:<name> --subject <id>`.

use std::env::var;
use std::sync::Arc;

use fundamental::AnyError;
use fundamental::db::SchemaName;
use fundamental::encryption::KeyManager;
use fundamental::jobs::{
    Fire, FiringJob, JobContext, JobMounts, JobsContext, JobsSettings, ManualJobs,
};
use fundamental::sql::{SqlConfig, SqlPool};
use fundamental::{commands_main, job, mount_jobs};

/// What `main`'s jobs reach.
struct Main;

/// Lapses a hold; here it only answers that it is done.
#[job]
async fn lapse_hold(
    _ctx: JobContext<'_, Main>,
    _job: &FiringJob<LapseHold>,
) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

mount_jobs! { LapseHold }

/// The context the commands run in: the jobs `main` mounts.
struct Commands {
    jobs: ManualJobs,
}

impl Commands {
    async fn connect() -> Self {
        let url = var("@DATABASE_URL_VAR@").expect("@DATABASE_URL_VAR@ is set");
        let schema = SchemaName::new(var("@DATABASE_SCHEMA_VAR@").expect("@DATABASE_SCHEMA_VAR@ is set"))
            .expect("a schema name");
        // A job row is sealed as an outbox row is, so the pool carries the outbox seal key.
        let sealing = KeyManager::builder()
            .with_local_key(KeyManager::OUTBOX_SEAL_KEY, &[0x51; 32])
            .build()
            .expect("an outbox seal key");
        let pool = SqlPool::connect(&SqlConfig::development(url.as_str()).default_schema(schema))
            .await
            .expect("the database")
            .with_key_manager(Arc::new(sealing));
        let jobs = ManualJobs::mounting(pool, register_jobs(JobMounts::new(Main)), JobsSettings::default())
            .expect("the mounted jobs");
        Self { jobs }
    }
}

impl JobsContext for Commands {
    fn jobs(&self) -> &ManualJobs {
        &self.jobs
    }
}

commands_main! {
    context = Commands::connect().await,
    commands = [fundamental::jobs::jobs],
}
"#;

/// [`JOB_COMMANDS`] with the variables it reads named, as [`fun_over`] sets them.
fn job_commands() -> String {
    JOB_COMMANDS
        .replace("@DATABASE_URL_VAR@", DATABASE_URL_VAR)
        .replace("@DATABASE_SCHEMA_VAR@", DATABASE_SCHEMA_VAR)
}

/// A schema of the test's own with the job table applied, as an app's migrations apply it.
async fn schema_with_jobs() -> SqlSchema {
    let schema = SqlSchema::mint().await.expect("a test schema");
    let dir = TempDir::new().expect("a temporary directory");
    MigrateRunner::new(
        MigrationConfig {
            migrations_dir: dir.path().to_path_buf(),
            environment: "test".to_owned(),
            is_protected: false,
        },
        MigrationGuard::new(1_000, Lints::default(), &[]),
    )
    .with_embedded(&JOBS_MIGRATIONS)
    .apply_sql(schema.pool())
    .await
    .expect("the job table applies");
    schema
}

/// `fun <args>` in the generated project at `root`, building where `fun build` does, with the
/// database of `schema` for the app's `commands` binary to connect to.
fn fun_over(root: &Path, schema: &SqlSchema, args: &[&str]) -> Output {
    fun_in_generated(root, args)
        .env_remove("RUST_LOG")
        .env(DATABASE_URL_VAR, schema.url())
        .env(DATABASE_SCHEMA_VAR, schema.name())
        .output()
        .unwrap_or_else(|error| panic!("spawn fun {args:?}: {error}"))
}

/// What a run printed, both streams, the build's progress left out.
fn said(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        build_errors(&output.stderr)
    )
}

/// A new project whose app `main` has a `commands` binary of [`JOB_COMMANDS`]. The project is
/// named as the one of
/// `a_generated_app_builds_until_a_recorded_name_vanishes_and_again_once_pinned_or_retired`, to
/// build where it does.
fn app_with_job_commands() -> (TempDir, PathBuf) {
    let (tmp, root) = new_project("syncapp_cr", &["--surfaces", "sync", "--yes"]);
    point_at_local_repo(&root);
    let app = root.join("apps/main");
    let manifest = app.join("Cargo.toml");
    replace_in(
        &manifest,
        "features = [\"app\", \"sync_server\", \"sql\"] }",
        "features = [\"app\", \"sync_server\", \"sql\", \"jobs\", \"encryption\"] }\ntokio = { workspace = true }",
    );
    replace_in(
        &manifest,
        "[dependencies]",
        "[[bin]]\nname = \"main-commands\"\npath = \"src/bin/commands.rs\"\n\n[dependencies]",
    );
    fs::create_dir_all(app.join("src/bin")).expect("create the bin directory");
    fs::write(app.join("src/bin/commands.rs"), job_commands()).expect("write commands.rs");
    (tmp, root)
}

/// `fun run jobs:<name>` through the `fun` binary: the app's `commands` binary builds, fires the
/// job it mounts in the test's schema and prints the outcome.
#[tokio::test(flavor = "multi_thread")]
async fn a_generated_app_builds_its_commands_and_fires_a_mounted_job_by_name() {
    let (_tmp, root) = app_with_job_commands();
    let schema = schema_with_jobs().await;

    let fired = fun_over(
        &root,
        &schema,
        &["run", "jobs:lapse_hold", "--subject", "hold/1"],
    );

    assert!(fired.status.success(), "{}", said(&fired));
    let stdout = String::from_utf8_lossy(&fired.stdout);
    assert!(
        stdout.contains("lapse_hold hold/1: fired"),
        "{}",
        said(&fired)
    );
}

/// `fun run jobs:<name>` for a name the app does not mount: the `commands` binary refuses it
/// and names the jobs it does mount.
#[tokio::test(flavor = "multi_thread")]
async fn a_generated_app_builds_its_commands_and_refuses_a_job_it_does_not_mount() {
    let (_tmp, root) = app_with_job_commands();
    let schema = schema_with_jobs().await;

    let refused = fun_over(
        &root,
        &schema,
        &["run", "jobs:lapse_hodl", "--subject", "hold/1"],
    );

    let refusal = said(&refused);
    assert!(!refused.status.success(), "{refusal}");
    assert!(refusal.contains("JOBS_016"), "{refusal}");
    assert!(refusal.contains("Mounted jobs: lapse_hold"), "{refusal}");
}

/// On Linux the host check runs only when `webkit2gtk-4.1` resolves via pkg-config.
#[test]
fn generated_native_app_compiles() {
    let (_tmp, root) = new_project("nativeproof", &["--surfaces", "web,native,sync", "--yes"]);
    point_at_local_repo(&root);

    let app = root.join("apps/main");
    assert!(app.join("src/live_boot.rs").exists(), "live_boot.rs exists");
    assert!(read(&app.join("src/live_boot.rs")).contains("provide_live_hosted"));
    assert!(read(&app.join("build.rs")).contains("Hydration::Live"));
    assert!(
        read(&app.join("native/src/lib.rs"))
            .contains(".sync_host(sync_host_config(), device_slices())")
    );

    let bundle = cargo_in_generated(
        &root,
        &[
            "check",
            "-p",
            "main",
            "--no-default-features",
            "--features",
            "tauri",
            "--target",
            "wasm32-unknown-unknown",
        ],
    );
    assert!(
        bundle.status.success(),
        "the generated app's webview bundle must compile with --features tauri on wasm:\n{}",
        String::from_utf8_lossy(&bundle.stderr)
    );
    assert!(
        !String::from_utf8_lossy(&bundle.stderr).contains("architecture checks are off"),
        "a new project starts checked:\n{}",
        String::from_utf8_lossy(&bundle.stderr)
    );

    let page = app.join("pages/index.rs");
    let humble = read(&page);
    fs::write(
        &page,
        format!("{humble}\n#[cfg(any())]\nfn planted() {{}}\n"),
    )
    .unwrap();
    let refused = cargo_in_generated(&root, &["check", "-p", "main"]);
    fs::write(&page, humble).unwrap();
    assert!(
        !refused.status.success() && String::from_utf8_lossy(&refused.stderr).contains("BUILD_027"),
        "a planted `cfg` in a page must refuse the generated build:\n{}",
        String::from_utf8_lossy(&refused.stderr)
    );

    if cfg!(target_os = "linux") && !webkit2gtk_available() {
        println!("skipping the native-host compile: webkit2gtk-4.1 not found via pkg-config");
        return;
    }
    let host = cargo_in_generated(&root, &["check", "-p", "main_native"]);
    assert!(
        host.status.success(),
        "the generated native host crate must compile for the desktop target:\n{}",
        String::from_utf8_lossy(&host.stderr)
    );
}

#[test]
fn build_platform_flags_require_the_native_surface() {
    let (_tmp, root) = new_project("nonative", &["--surfaces", "worker", "--yes"]);
    let out = run_in(&root, &["build", "--platform", "ios"]);
    assert!(!out.status.success(), "must refuse without native");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("does not declare a 'native' surface"),
        "expected SurfaceNotDeclared: {stderr}"
    );

    let out = run_in(&root, &["build", "--bundle"]);
    assert!(!out.status.success(), "must refuse --bundle without native");
}

#[test]
fn native_only_app_is_a_library_with_the_native_tree() {
    let (_tmp, root) = new_project("nativeonly", &["--surfaces", "native", "--yes"]);
    let app = root.join("apps/main");

    assert!(!app.join("src/main.rs").exists(), "no server binary");
    let cargo = read(&app.join("Cargo.toml"));
    assert!(!cargo.contains("[[bin]]"), "no [[bin]] section");
    assert!(cargo.contains("tauri = [\"hydrate\", \"fundamental/web-hydrate-tauri\"]"));

    for file in [
        "native/Cargo.toml",
        "native/build.rs",
        "native/tauri.conf.json",
        "native/capabilities/default.json",
        "native/src/lib.rs",
        "native/src/main.rs",
        "native/src/platform_hooks.rs",
        "native/icons/icon.png",
        "native/icons/icon.icns",
        "native/icons/icon.ico",
        "native/icons/32x32.png",
        "native/icons/128x128.png",
        "native/icons/128x128@2x.png",
        "native/platforms/README.md",
        "native/platforms/macos/hooks.rs",
        "native/platforms/windows/hooks.rs",
        "native/platforms/linux/hooks.rs",
        "native/platforms/ios/Package.swift",
        "native/platforms/ios/Sources/HooksPlugin.swift",
        "native/platforms/android/build.gradle.kts",
        "native/platforms/android/src/main/java/HooksPlugin.kt",
        "native/hooks/Cargo.toml",
        "native/hooks/build.rs",
        "native/hooks/src/lib.rs",
    ] {
        assert!(app.join(file).exists(), "missing {file}");
    }

    assert!(manifest_text(&root).contains("native = {}"));
    let workspace = read(&root.join("Cargo.toml"));
    assert!(workspace.contains("\"apps/main/native\""));
    assert!(workspace.contains("\"apps/main/native/hooks\""));
    assert!(workspace.contains("tauri-plugin = \"2\""));
    let ignore = read(&root.join(".gitignore"));
    assert!(ignore.contains("apps/*/native/gen/apple/build/"));
    assert!(
        !ignore.contains("apps/*/native/gen/\n"),
        "gen/ itself stays committed"
    );
}

fn webkit2gtk_available() -> bool {
    Command::new("pkg-config")
        .args(["--exists", "webkit2gtk-4.1"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Points `fundamental` at this checkout, for an offline build.
fn point_at_local_repo(root: &Path) {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("cli crate has a parent (the workspace root)");
    let git = "https://github.com/sounds-global/fundamental";
    let cargo_path = root.join("Cargo.toml");
    let cargo = read(&cargo_path).replace(
        &format!("fundamental = {{ git = \"{git}\" }}"),
        &format!("fundamental = {{ path = \"{}\" }}", repo.display()),
    );
    fs::write(&cargo_path, cargo).unwrap();

    // A domain with messages builds them with `fundamental_messages_build`, a build dependency.
    let messages_build = repo.join("crates/messages_build");
    for domain in fs::read_dir(root.join("domain"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let manifest = domain.path().join("Cargo.toml");
        if !manifest.is_file() {
            continue;
        }
        let text = read(&manifest).replace(
            &format!("fundamental_messages_build = {{ git = \"{git}\" }}"),
            &format!(
                "fundamental_messages_build = {{ path = \"{}\" }}",
                messages_build.display()
            ),
        );
        fs::write(&manifest, text).unwrap();
    }

    let build_crate = repo.join("crates/build");
    for manifest in [
        root.join("apps/main/Cargo.toml"),
        root.join("apps/main/native/Cargo.toml"),
    ] {
        if !manifest.exists() {
            continue;
        }
        let text = read(&manifest).replace(
            &format!("fundamental_build = {{ git = \"{git}\" }}"),
            &format!(
                "fundamental_build = {{ path = \"{}\" }}",
                build_crate.display()
            ),
        );
        fs::write(&manifest, text).unwrap();
    }
}

/// Every file under `dir`, with its contents, sorted by path.
fn snapshot(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(&next).unwrap_or_else(|e| panic!("read_dir {next:?}: {e}")) {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let contents = read(&path);
                files.push((path, contents));
            }
        }
    }
    files.sort();
    files
}

/// A second run for an existing target fails with `CLI_085`, names the file, and writes nothing.
fn assert_refuses_to_overwrite(root: &Path, args: &[&str], target: &str) {
    let first = run_in(root, args);
    assert!(first.status.success(), "the first run failed: {first:?}");
    let target_path = root.join(target);
    fs::write(&target_path, "// edited by hand\n").expect("edit the generated file");
    let before = snapshot(root);

    let second = run_in(root, args);

    assert!(
        !second.status.success(),
        "a second run must fail: {second:?}"
    );
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert!(stderr.contains("CLI_085"), "expected CLI_085: {stderr}");
    assert!(stderr.contains(target), "the file is not named: {stderr}");
    assert_eq!(
        read(&target_path),
        "// edited by hand\n",
        "the existing file was replaced"
    );
    assert_eq!(snapshot(root), before, "the refusal wrote something");
}

#[test]
fn generate_action_refuses_to_overwrite_an_existing_action() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    assert_refuses_to_overwrite(
        &root,
        &["generate", "action", "greet"],
        "domain/acme/src/actions/greet.rs",
    );
}

#[test]
fn generate_slice_refuses_to_overwrite_an_existing_slice() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    assert_refuses_to_overwrite(
        &root,
        &["generate", "slice", "mine"],
        "domain/acme/src/slices/mine.rs",
    );
}

#[test]
fn generate_model_refuses_to_overwrite_an_existing_model() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    assert_refuses_to_overwrite(
        &root,
        &["generate", "model", "Post"],
        "domain/acme/src/models/post.rs",
    );
}

/// `--force` is not a flag of the generator: the run is refused and writes nothing.
fn assert_takes_no_force_flag(args: &[&str]) {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    let before = snapshot(&root);

    let out = run_in(&root, args);

    assert!(!out.status.success(), "{args:?} must be refused: {out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("--force"), "{args:?}: {stderr}");
    assert_eq!(snapshot(&root), before, "{args:?} wrote something");
}

#[test]
fn generate_model_takes_no_force_flag() {
    assert_takes_no_force_flag(&["generate", "model", "Post", "--force"]);
}

#[test]
fn generate_action_takes_no_force_flag() {
    assert_takes_no_force_flag(&["generate", "action", "greet", "--force"]);
}

#[test]
fn generate_slice_takes_no_force_flag() {
    assert_takes_no_force_flag(&["generate", "slice", "mine", "--force"]);
}

/// A new domain-only project `acme` whose domain was made with no `--with`: a bare crate.
fn bare_project() -> (TempDir, PathBuf) {
    new_project("acme", &["--yes"])
}

#[test]
fn an_action_generated_into_a_bare_domain_adds_the_actions_module() {
    let (_tmp, root) = bare_project();

    generated_stdout(&root, &["action", "greet"]);

    assert!(root.join("domain/acme/src/actions/mod.rs").is_file());
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(lib.contains("\npub mod actions;\n"), "{lib}");
}

#[test]
fn an_action_generated_into_a_bare_domain_adds_the_server_build_off_wasm() {
    let (_tmp, root) = bare_project();

    generated_stdout(&root, &["action", "greet"]);

    let manifest = read(&root.join("domain/acme/Cargo.toml"));
    assert!(
        manifest.contains(
            "[target.'cfg(not(target_arch = \"wasm32\"))'.dependencies]\n\
             fundamental = { workspace = true, features = [\"server\"] }\n"
        ),
        "{manifest}"
    );
}

#[test]
fn an_action_generated_into_a_bare_domain_reports_each_addition() {
    let (_tmp, root) = bare_project();

    let stdout = generated_stdout(&root, &["action", "greet"]);

    for addition in [
        "added the `actions` module to domain_acme",
        "added the `fundamental` dependency to domain_acme",
        "added the `serde` dependency to domain_acme",
        "added the `fundamental` dependency with `server` off wasm to domain_acme",
    ] {
        assert!(stdout.contains(addition), "{addition}: {stdout}");
    }
}

#[test]
fn an_action_generated_into_a_domain_with_actions_adds_nothing() {
    let (_tmp, root) = new_project("acme", &["--yes", "--with", "actions"]);

    let stdout = generated_stdout(&root, &["action", "greet"]);

    assert!(!stdout.contains("added "), "{stdout}");
}

#[test]
fn a_slice_generated_into_a_bare_domain_adds_the_sync_features_and_reports_each() {
    let (_tmp, root) = bare_project();

    let stdout = generated_stdout(&root, &["slice", "mine"]);

    let manifest: toml::Table = read(&root.join("domain/acme/Cargo.toml")).parse().unwrap();
    let features = manifest["features"].as_table().unwrap();
    for feature in ["sync", "device", "sync-server"] {
        assert!(features.contains_key(feature), "{feature}: {features:?}");
        let reported = format!("added the `{feature}` feature to domain_acme");
        assert!(stdout.contains(&reported), "{reported}: {stdout}");
    }
    assert!(
        stdout.contains("added the `slices` module to domain_acme"),
        "{stdout}"
    );
}

#[test]
fn a_model_generated_into_a_bare_domain_adds_the_models_module_and_reports_it() {
    let (_tmp, root) = bare_project();

    let stdout = generated_stdout(&root, &["model", "Post", "-f", "title:String"]);

    assert!(root.join("domain/acme/src/models/mod.rs").is_file());
    assert!(
        stdout.contains("added the `models` module to domain_acme"),
        "{stdout}"
    );
    let models = read(&root.join("domain/acme/src/models/mod.rs"));
    assert!(models.starts_with("//! Domain models"), "{models}");
    assert!(models.contains("pub mod post;"), "{models}");
}

#[test]
fn a_model_generated_into_a_bare_domain_reports_uuid_and_the_engine_features() {
    let (_tmp, root) = bare_project();

    let stdout = generated_stdout(&root, &["model", "Post", "-f", "title:String"]);

    for addition in [
        "added the `uuid` dependency to domain_acme",
        "added the `sql` feature (`fundamental/sql`) to domain_acme",
        "added the `server` feature to domain_acme",
        "added the `server` feature's `sql` entry to domain_acme",
    ] {
        assert!(stdout.contains(addition), "{addition}: {stdout}");
    }
}

#[test]
fn a_second_model_in_the_same_domain_adds_and_reports_nothing() {
    let (_tmp, root) = bare_project();
    generated_stdout(&root, &["model", "Post", "-f", "title:String"]);

    let stdout = generated_stdout(&root, &["model", "Comment", "-f", "body:String"]);

    assert!(!stdout.contains("added "), "{stdout}");
}

#[test]
fn a_slice_generated_into_a_bare_domain_reports_uuid_and_the_engine_features() {
    let (_tmp, root) = bare_project();

    let stdout = generated_stdout(&root, &["slice", "mine"]);

    for addition in [
        "added the `uuid` dependency to domain_acme",
        "added the `sql` feature (`fundamental/sql`) to domain_acme",
        "added the `server` feature's `sql` entry to domain_acme",
    ] {
        assert!(stdout.contains(addition), "{addition}: {stdout}");
    }
}

#[test]
fn a_model_generated_into_a_bare_domain_gives_server_its_whole_definition() {
    let (_tmp, root) = bare_project();

    generated_stdout(&root, &["model", "Post", "-f", "title:String"]);

    let manifest = read(&root.join("domain/acme/Cargo.toml"));
    assert!(
        manifest.contains("server = [\"fundamental/server\", \"sql\"]"),
        "{manifest}"
    );
}

/// The bare domain `acme` defining `sync` without the framework's own sync.
fn domain_with_a_hand_defined_sync() -> (TempDir, PathBuf) {
    let (tmp, root) = bare_project();
    let manifest = root.join("domain/acme/Cargo.toml");
    let text = format!("{}\n[features]\nsync = []\n", read(&manifest));
    fs::write(&manifest, text).unwrap();
    (tmp, root)
}

#[test]
fn a_slice_is_refused_when_the_domain_defines_sync_differently() {
    let (_tmp, root) = domain_with_a_hand_defined_sync();

    let out = run_in(&root, &["generate", "slice", "mine"]);

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[CLI_091]")
            && stderr.contains("`domain_acme` defines its `sync` feature differently"),
        "{stderr}"
    );
}

#[test]
fn a_refused_slice_writes_nothing() {
    let (_tmp, root) = domain_with_a_hand_defined_sync();
    let before = snapshot(&root.join("domain"));

    run_in(&root, &["generate", "slice", "mine"]);

    assert_eq!(snapshot(&root.join("domain")), before);
}

/// An API project `acme` whose app `main` serves actions from `fun new`.
fn api_project() -> (TempDir, PathBuf) {
    new_project("acme", &["--surfaces", "api", "--yes"])
}

#[test]
fn an_action_generated_for_an_app_is_added_to_its_action_mount_list() {
    let (_tmp, root) = api_project();

    generated_stdout(&root, &["action", "create_invoice", "--app", "main"]);

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains("\nuse domain_acme::CreateInvoice;\n")
            && lib.contains("fundamental::mount_actions! { CreateInvoice }\n"),
        "{lib}"
    );
}

/// A web project `acme` whose app `main` serves actions from `fun new`.
fn web_project() -> (TempDir, PathBuf) {
    new_project("acme", &["--surfaces", "web", "--yes"])
}

#[test]
fn an_action_generated_for_a_web_app_is_imported_and_listed_by_its_bare_name() {
    let (_tmp, root) = web_project();

    generated_stdout(&root, &["action", "create_invoice", "--app", "main"]);

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains("\nuse domain_acme::CreateInvoice;\n")
            && lib.contains("fundamental::mount_actions! { CreateInvoice }\n")
            && !lib.contains("domain_acme::CreateInvoice }"),
        "{lib}"
    );
}

#[test]
fn a_second_action_joins_the_first_with_its_own_import() {
    let (_tmp, root) = web_project();

    generated_stdout(&root, &["action", "create_invoice", "--app", "main"]);
    generated_stdout(&root, &["action", "send_invoice", "--app", "main"]);

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains("\nuse domain_acme::CreateInvoice;\nuse domain_acme::SendInvoice;\n")
            && lib.contains("fundamental::mount_actions! { CreateInvoice, SendInvoice }\n"),
        "{lib}"
    );
}

/// A web app serving a generated action compiles for the server and for the browser.
#[test]
fn an_action_wired_into_a_web_app_builds() {
    let (_tmp, root) = web_project();
    generated_stdout(&root, &["action", "create_invoice", "--app", "main"]);
    point_at_local_repo(&root);

    let server = cargo_in_generated(&root, &["check", "-p", "main"]);
    assert!(
        server.status.success(),
        "the web app serving the generated action must compile for the server:\n{}",
        String::from_utf8_lossy(&server.stderr)
    );
    let browser = cargo_in_generated(
        &root,
        &[
            "check",
            "-p",
            "main",
            "--lib",
            "--no-default-features",
            "--features",
            "hydrate",
            "--target",
            "wasm32-unknown-unknown",
        ],
    );
    let stderr = String::from_utf8_lossy(&browser.stderr);
    assert!(
        browser.status.success() && !stderr.contains("unused import"),
        "the web app serving the generated action must compile for the browser:\n{stderr}"
    );
}

/// A project `acme` whose app `main` is a web app with a native shell, synced.
fn native_sync_project() -> (TempDir, PathBuf) {
    new_project("acme", &["--surfaces", "web,native,sync", "--yes"])
}

#[test]
fn a_slice_generated_for_an_app_is_added_to_its_server_mount_list() {
    let (_tmp, root) = native_sync_project();

    generated_stdout(&root, &["slice", "mine", "--app", "main"]);

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains("fundamental::mount_slices! { domain_acme::slices::Mine }\n"),
        "{lib}"
    );
}

#[test]
fn a_slice_generated_for_a_native_app_is_added_to_its_device_mount_list() {
    let (_tmp, root) = native_sync_project();

    generated_stdout(&root, &["slice", "mine", "--app", "main"]);

    let lib = read(&root.join("apps/main/native/src/lib.rs"));
    assert!(
        lib.contains("fundamental::mount_device_slices! { domain_acme::slices::Mine }\n"),
        "{lib}"
    );
}

#[test]
fn a_native_app_given_a_slice_depends_on_its_domain() {
    let (_tmp, root) = native_sync_project();

    generated_stdout(&root, &["slice", "mine", "--app", "main"]);

    let manifest = read(&root.join("apps/main/native/Cargo.toml"));
    assert!(
        manifest.contains("domain_acme = { workspace = true, features = [\"sync\"] }"),
        "{manifest}"
    );
}

#[test]
fn an_action_wired_into_an_app_is_not_left_to_paste() {
    let (_tmp, root) = api_project();

    let stdout = generated_stdout(&root, &["action", "create_invoice", "--app", "main"]);

    assert!(
        stdout.contains("added `use domain_acme::CreateInvoice;` to apps/main/src/lib.rs")
            && stdout.contains("added CreateInvoice to `mount_actions!` in apps/main/src/lib.rs")
            && !stdout.contains("serve it"),
        "{stdout}"
    );
}

#[test]
fn an_unattended_action_without_an_app_edits_no_app_and_prints_the_mount_line() {
    let (_tmp, root) = api_project();
    let before = read(&root.join("apps/main/src/lib.rs"));

    let stdout = generated_stdout(&root, &["action", "create_invoice"]);

    assert_eq!(read(&root.join("apps/main/src/lib.rs")), before);
    assert!(
        stdout.contains("use domain_acme::CreateInvoice;")
            && stdout.contains("fundamental::mount_actions! { CreateInvoice }"),
        "{stdout}"
    );
    assert_no_crate_qualified_action_entry(&stdout);
}

/// Asserts that no `mount_actions!` line in `stdout` lists an entry by a path: in a web app the
/// list reaches each marker from its generated `actions` module, where a crate name is not found.
fn assert_no_crate_qualified_action_entry(stdout: &str) {
    for line in stdout.lines() {
        if let Some((_, rest)) = line.split_once("mount_actions! {") {
            let entries = rest.split('}').next().unwrap_or_default();
            assert!(!entries.contains("::"), "{line}\n{stdout}");
        }
    }
}

#[test]
fn an_action_generated_for_several_apps_is_added_to_each() {
    let (_tmp, root) = api_project();
    let added = run_in(
        &root,
        &["add", "app", "admin", "--surfaces", "api", "--yes"],
    );
    assert!(added.status.success(), "add app failed: {added:?}");

    generated_stdout(&root, &["action", "create_invoice", "--app", "main,admin"]);

    for app in ["main", "admin"] {
        let lib = read(&root.join(format!("apps/{app}/src/lib.rs")));
        assert!(
            lib.contains("\nuse domain_acme::CreateInvoice;\n")
                && lib.contains("fundamental::mount_actions! { CreateInvoice }\n"),
            "{app}: {lib}"
        );
    }
}

#[test]
fn an_action_already_in_an_apps_mount_list_is_not_added_twice() {
    let (_tmp, root) = api_project();
    let lib_path = root.join("apps/main/src/lib.rs");
    let listed = read(&lib_path).replace(
        "fundamental::mount_actions! {}",
        "fundamental::mount_actions! { domain_acme::CreateInvoice }",
    );
    fs::write(&lib_path, &listed).unwrap();

    let stdout = generated_stdout(&root, &["action", "create_invoice", "--app", "main"]);

    assert_eq!(read(&lib_path), listed);
    assert!(
        stdout.contains("already lists domain_acme::CreateInvoice"),
        "{stdout}"
    );
}

#[test]
fn an_action_imported_and_listed_by_its_bare_name_is_not_added_twice() {
    let (_tmp, root) = api_project();
    let lib_path = root.join("apps/main/src/lib.rs");
    generated_stdout(&root, &["action", "create_invoice", "--app", "main"]);
    fs::remove_file(root.join("domain/acme/src/actions/create_invoice.rs")).unwrap();
    let listed = read(&lib_path);

    let stdout = generated_stdout(&root, &["action", "create_invoice", "--app", "main"]);

    assert_eq!(read(&lib_path), listed);
    assert!(stdout.contains("already lists CreateInvoice"), "{stdout}");
}

/// The project `acme` whose API app `main` lists `domain_acme::SendInvoice` crate-qualified, as
/// an older `fun` wrote it, then is given the action `create_invoice`; the library after.
fn action_beside_a_crate_qualified_entry() -> (TempDir, PathBuf, String) {
    let (tmp, root) = api_project();
    generated_stdout(&root, &["action", "send_invoice"]);
    let lib_path = root.join("apps/main/src/lib.rs");
    let older = read(&lib_path).replace(
        "fundamental::mount_actions! {}",
        "fundamental::mount_actions! { domain_acme::SendInvoice }",
    );
    fs::write(&lib_path, older).unwrap();

    generated_stdout(&root, &["action", "create_invoice", "--app", "main"]);

    let lib = read(&lib_path);
    (tmp, root, lib)
}

#[test]
fn a_crate_qualified_entry_is_left_as_it_is_beside_a_new_action() {
    let (_tmp, _root, lib) = action_beside_a_crate_qualified_entry();
    assert!(
        lib.contains("\nuse domain_acme::CreateInvoice;\n")
            && lib.contains(
                "fundamental::mount_actions! { domain_acme::SendInvoice, CreateInvoice }\n"
            ),
        "{lib}"
    );
}

/// An API app listing one action crate-qualified and one by its bare name compiles.
#[test]
fn an_action_beside_a_crate_qualified_entry_builds() {
    let (_tmp, root, _lib) = action_beside_a_crate_qualified_entry();
    point_at_local_repo(&root);

    let checked = cargo_in_generated(&root, &["check", "-p", "main"]);
    assert!(
        checked.status.success(),
        "the API app serving both spellings must compile:\n{}",
        String::from_utf8_lossy(&checked.stderr)
    );
}

#[test]
fn an_action_whose_name_another_domain_serves_leaves_the_app_and_says_what_to_add() {
    let (_tmp, root) = api_project();
    generated_stdout(&root, &["action", "create_thing", "--app", "main"]);
    let added = run_in(
        &root,
        &["add", "domain", "billing", "--app", "main", "--yes"],
    );
    assert!(added.status.success(), "add domain failed: {added:?}");
    let lib_path = root.join("apps/main/src/lib.rs");
    let before = read(&lib_path);

    let stdout = generated_stdout(
        &root,
        &[
            "action",
            "create_thing",
            "--domain",
            "billing",
            "--app",
            "main",
        ],
    );

    assert_eq!(read(&lib_path), before);
    assert!(
        root.join("domain/billing/src/actions/create_thing.rs")
            .is_file()
    );
    assert!(
        stdout.contains("warning:")
            && stdout.contains("the name CreateThing is taken")
            && stdout.contains("use domain_billing::CreateThing;")
            && stdout.contains("fundamental::mount_actions! { CreateThing }")
            && !stdout.contains(" as "),
        "{stdout}"
    );
}

/// Generates the action `create_invoice` for `main` after its `lib.rs` is rewritten by `edit`;
/// the file as it was rewritten and what the run printed.
fn action_beside_an_edited_mount_list(edit: impl Fn(&str) -> String) -> (String, String, String) {
    let (_tmp, root) = api_project();
    let lib_path = root.join("apps/main/src/lib.rs");
    let edited = edit(&read(&lib_path));
    fs::write(&lib_path, &edited).unwrap();

    let stdout = generated_stdout(&root, &["action", "create_invoice", "--app", "main"]);

    (edited, read(&lib_path), stdout)
}

#[test]
fn a_restructured_mount_list_is_left_unchanged_with_the_line_printed_and_a_warning() {
    let (edited, after, stdout) = action_beside_an_edited_mount_list(|lib| {
        lib.replace(
            "fundamental::mount_actions! {}",
            "fundamental::mount_actions! {\n    domain_acme::Other,\n}",
        )
    });

    assert_eq!(after, edited);
    assert!(
        stdout.contains("warning:")
            && stdout.contains("the list does not close on the line it opens")
            && stdout.contains("use domain_acme::CreateInvoice;")
            && stdout.contains("fundamental::mount_actions! { CreateInvoice }"),
        "{stdout}"
    );
    assert_no_crate_qualified_action_entry(&stdout);
}

#[test]
fn a_missing_mount_list_is_left_missing_with_the_line_printed_and_a_warning() {
    let (edited, after, stdout) =
        action_beside_an_edited_mount_list(|lib| lib.replace("fundamental::mount_actions! {}", ""));

    assert_eq!(after, edited);
    assert!(
        stdout.contains("warning:")
            && stdout.contains("it declares no such list")
            && stdout.contains("use domain_acme::CreateInvoice;")
            && stdout.contains("fundamental::mount_actions! { CreateInvoice }"),
        "{stdout}"
    );
    assert_no_crate_qualified_action_entry(&stdout);
}

#[test]
fn an_action_for_an_app_that_does_not_exist_is_refused_and_writes_nothing() {
    let (_tmp, root) = api_project();

    let out = run_in(
        &root,
        &["generate", "action", "create_invoice", "--app", "nope"],
    );

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[CLI_009]"), "{stderr}");
    assert!(!root.join("domain/acme/src/actions").exists());
}

#[test]
fn an_action_for_an_app_that_does_not_depend_on_its_domain_is_refused_and_writes_nothing() {
    let (_tmp, root) = api_project();
    let added = run_in(&root, &["add", "domain", "billing", "--yes"]);
    assert!(added.status.success(), "add domain failed: {added:?}");

    let out = run_in(
        &root,
        &[
            "generate", "action", "charge", "--domain", "billing", "--app", "main",
        ],
    );

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[CLI_094]")
            && stderr.contains("`main` does not depend on `domain_billing`"),
        "{stderr}"
    );
    assert!(!root.join("domain/billing/src/actions").exists());
}

#[test]
fn an_action_for_an_app_with_no_surface_that_serves_it_warns_and_prints_the_line() {
    let (_tmp, root) = new_project("acme", &["--surfaces", "worker", "--yes"]);
    let before = read(&root.join("apps/main/src/lib.rs"));

    let stdout = generated_stdout(&root, &["action", "create_invoice", "--app", "main"]);

    assert_eq!(read(&root.join("apps/main/src/lib.rs")), before);
    assert!(
        stdout.contains("warning:")
            && stdout.contains("no surface that serves the new action")
            && stdout.contains("use domain_acme::CreateInvoice;")
            && stdout.contains("fundamental::mount_actions! { CreateInvoice }"),
        "{stdout}"
    );
    assert_no_crate_qualified_action_entry(&stdout);
}

#[test]
fn an_action_wired_into_an_api_app_builds() {
    let (_tmp, root) = api_project();
    generated_stdout(&root, &["action", "create_invoice", "--app", "main"]);
    point_at_local_repo(&root);

    let checked = cargo_in_generated(&root, &["check", "-p", "main"]);
    assert!(
        checked.status.success(),
        "the API app serving the generated action must compile:\n{}",
        String::from_utf8_lossy(&checked.stderr)
    );
}

#[test]
fn an_action_is_wired_into_an_app_of_an_older_project_by_the_single_domain_crate() {
    let (_tmp, root) = single_domain_project();
    let added = run_in(&root, &["add", "surface", "api"]);
    assert!(added.status.success(), "add surface failed: {added:?}");

    generated_stdout(&root, &["action", "greet", "--app", "main"]);

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains("\nuse domain::Greet;\n")
            && lib.contains("fundamental::mount_actions! { Greet }\n"),
        "{lib}"
    );
}

/// The arguments of `fun generate projection summary` over the slice `mine`'s row model.
const PROJECTION: [&str; 4] = ["projection", "summary", "--source", "slices::MineRow"];

/// The project `acme` with a sync app `main` and the slice `mine` to project from.
fn sync_project_with_a_slice() -> (TempDir, PathBuf) {
    let (tmp, root) = new_project("acme", &["--surfaces", "sync", "--yes"]);
    generated_stdout(&root, &["slice", "mine"]);
    (tmp, root)
}

#[test]
fn generate_projection_writes_its_model_and_handler_naming_its_sources() {
    let (_tmp, root) = sync_project_with_a_slice();

    generated_stdout(&root, &PROJECTION);

    let projection = read(&root.join("domain/acme/src/projections/summary.rs"));
    assert!(
        projection.contains("pub struct SummaryRow {"),
        "{projection}"
    );
    assert!(
        projection.contains("#[model(offline, syncable, table = \"summary\")]"),
        "{projection}"
    );
    assert!(
        projection
            .contains("#[projection(SummaryRow, sources(crate::slices::MineRow), \"summary\")]"),
        "{projection}"
    );
    assert!(
        projection.contains("pub async fn summary(\n    _ctx: ProjectionContext,"),
        "{projection}"
    );
    let projections_mod = read(&root.join("domain/acme/src/projections/mod.rs"));
    assert!(
        projections_mod.contains("mod summary;"),
        "{projections_mod}"
    );
    assert!(
        projections_mod.contains("pub use summary::*;"),
        "{projections_mod}"
    );
}

#[test]
fn a_projection_generated_into_a_domain_without_the_choice_adds_the_module_and_features_and_reports_each()
 {
    let (_tmp, root) = bare_project();

    let stdout = generated_stdout(&root, &["projection", "summary", "--source", "Message"]);

    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(
        lib.contains("#[cfg(feature = \"sync-server\")]\npub mod projections;\n"),
        "{lib}"
    );
    assert!(
        stdout.contains("added the `projections` module to domain_acme"),
        "{stdout}"
    );
    let manifest: toml::Table = read(&root.join("domain/acme/Cargo.toml")).parse().unwrap();
    let features = manifest["features"].as_table().unwrap();
    for feature in ["sync", "device", "sync-server"] {
        assert!(features.contains_key(feature), "{feature}: {features:?}");
        let reported = format!("added the `{feature}` feature to domain_acme");
        assert!(stdout.contains(&reported), "{reported}: {stdout}");
    }
}

#[test]
fn a_projection_generated_into_a_domain_with_the_choice_adds_nothing() {
    let (_tmp, root) = new_project("acme", &["--yes", "--with", "projections"]);

    let stdout = generated_stdout(&root, &["projection", "summary", "--source", "Message"]);

    assert!(!stdout.contains("added "), "{stdout}");
}

#[test]
fn a_projection_generated_for_an_app_is_added_to_its_projection_mount_list() {
    let (_tmp, root) = sync_project_with_a_slice();

    let mut args = PROJECTION.to_vec();
    args.extend(["--app", "main"]);
    let stdout = generated_stdout(&root, &args);

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains("fundamental::mount_projections! { domain_acme::projections::Summary }\n"),
        "{lib}"
    );
    assert!(
        stdout.contains(
            "added domain_acme::projections::Summary to `mount_projections!` in apps/main/src/lib.rs"
        ) && !stdout.contains("keep it fresh"),
        "{stdout}"
    );
}

#[test]
fn an_unattended_projection_without_an_app_edits_no_app_and_prints_the_mount_line() {
    let (_tmp, root) = sync_project_with_a_slice();
    let before = read(&root.join("apps/main/src/lib.rs"));

    let stdout = generated_stdout(&root, &PROJECTION);

    assert_eq!(read(&root.join("apps/main/src/lib.rs")), before);
    assert!(
        stdout.contains("mount_projections! { domain_acme::projections::Summary }"),
        "{stdout}"
    );
}

#[test]
fn a_projection_for_an_app_without_sync_warns_and_prints_the_line() {
    let (_tmp, root) = api_project();
    let before = read(&root.join("apps/main/src/lib.rs"));

    let stdout = generated_stdout(
        &root,
        &[
            "projection",
            "summary",
            "--source",
            "Message",
            "--app",
            "main",
        ],
    );

    assert_eq!(read(&root.join("apps/main/src/lib.rs")), before);
    assert!(
        stdout.contains("warning:")
            && stdout.contains("no surface that serves the new projection")
            && stdout
                .contains("fundamental::mount_projections! { domain_acme::projections::Summary }"),
        "{stdout}"
    );
}

#[test]
fn generate_projection_refuses_to_overwrite_an_existing_projection() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    assert_refuses_to_overwrite(
        &root,
        &["generate", "projection", "summary", "--source", "Message"],
        "domain/acme/src/projections/summary.rs",
    );
}

#[test]
fn generate_projection_takes_no_force_flag() {
    assert_takes_no_force_flag(&[
        "generate",
        "projection",
        "summary",
        "--source",
        "Message",
        "--force",
    ]);
}

#[test]
fn generate_projection_writes_into_the_domain_named_by_the_flag() {
    let (_tmp, root) = several_domains_project();

    generated_stdout(
        &root,
        &[
            "projection",
            "summary",
            "--source",
            "Message",
            "--domain",
            "billing",
        ],
    );

    assert!(
        root.join("domain/billing/src/projections/summary.rs")
            .is_file()
    );
    assert!(!root.join("domain/acme/src/projections").exists());
}

#[test]
fn an_unattended_generate_projection_refuses_to_choose_among_several_domains() {
    let (_tmp, root) = several_domains_project();

    let out = run_in(
        &root,
        &["generate", "projection", "summary", "--source", "Message"],
    );

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_053") && stderr.contains("acme, billing"),
        "{stderr}"
    );
    for domain in ["acme", "billing"] {
        let projections = root.join("domain").join(domain).join("src/projections");
        assert!(!projections.exists(), "{domain}");
    }
}

#[test]
fn generate_projection_refuses_the_removed_crate_flag() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let out = run_in(
        &root,
        &[
            "generate",
            "projection",
            "summary",
            "--source",
            "Message",
            "--crate",
            "domain",
        ],
    );

    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(!root.join("domain/acme/src/projections").exists());
}

#[test]
fn generate_projection_without_a_source_is_a_usage_error_that_writes_nothing() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    let before = snapshot(&root);

    let out = run_in(&root, &["generate", "projection", "summary"]);

    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("--source"), "{stderr}");
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_projection_source_that_is_no_path_is_refused_and_writes_nothing() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    let before = snapshot(&root);

    let out = run_in(
        &root,
        &[
            "generate",
            "projection",
            "summary",
            "--source",
            "slices::Mine-Row",
        ],
    );

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[CLI_095]") && stderr.contains("`Mine-Row` is not a Rust identifier"),
        "{stderr}"
    );
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_projection_with_several_sources_names_each() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    generated_stdout(
        &root,
        &[
            "projection",
            "summary",
            "--source",
            "slices::MineRow,Message",
        ],
    );

    let projection = read(&root.join("domain/acme/src/projections/summary.rs"));
    assert!(
        projection.contains("sources(crate::slices::MineRow, crate::Message)"),
        "{projection}"
    );
}

#[test]
fn a_projection_is_generated_into_the_single_domain_crate_of_an_older_project() {
    let (_tmp, root) = single_domain_project();

    let stdout = generated_stdout(&root, &["projection", "summary", "--source", "Message"]);

    assert!(root.join("domain/src/projections/summary.rs").is_file());
    assert!(!root.join("domain").join(SINGLE).exists());
    assert!(
        stdout.contains("mount_projections! { domain::projections::Summary }"),
        "{stdout}"
    );
}

#[test]
fn a_projection_wired_into_a_sync_app_builds_for_the_sync_server_and_its_domain_for_the_device() {
    let (_tmp, root) = sync_project_with_a_slice();
    let mut args = PROJECTION.to_vec();
    args.extend(["--app", "main"]);
    generated_stdout(&root, &args);
    point_at_local_repo(&root);

    let server = cargo_in_generated(&root, &["check", "-p", "main"]);
    assert!(
        server.status.success(),
        "the sync app keeping the generated projection fresh must compile:\n{}",
        String::from_utf8_lossy(&server.stderr)
    );
    let device = cargo_in_generated(
        &root,
        &[
            "check",
            "-p",
            "domain_acme",
            "--features",
            "device",
            "--target",
            "wasm32-unknown-unknown",
        ],
    );
    assert!(
        device.status.success(),
        "the domain must still compile for a wasm device with --features device:\n{}",
        String::from_utf8_lossy(&device.stderr)
    );
}

#[test]
fn a_new_sync_project_with_projections_compiles_for_the_sync_server_and_the_device() {
    let (_tmp, root) = new_project(
        "pproof",
        &["--surfaces", "sync", "--with", "projections", "--yes"],
    );
    point_at_local_repo(&root);

    assert_cargo_check(&root, &["check", "-p", "main"], "the sync server");
    assert_cargo_check(
        &root,
        &[
            "check",
            "-p",
            "domain_pproof",
            "--features",
            "device",
            "--target",
            "wasm32-unknown-unknown",
        ],
        "a wasm device",
    );
}

const EVENT: [&str; 2] = ["event", "order_placed"];

/// The project `acme` with a worker app `main`.
fn worker_project() -> (TempDir, PathBuf) {
    new_project("acme", &["--surfaces", "worker", "--yes"])
}

#[test]
fn generate_event_writes_one_message_type_bound_to_its_subject() {
    let (_tmp, root) = bare_project();

    generated_stdout(
        &root,
        &["event", "order_placed", "--subject", "shop.orders.placed"],
    );

    let event = read(&root.join("domain/acme/src/events/order_placed.rs"));
    assert!(
        event.contains(
            "#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Message)]\n\
             #[subject = \"shop.orders.placed\"]\n\
             pub struct OrderPlaced {"
        ),
        "{event}"
    );
    let events_mod = read(&root.join("domain/acme/src/events/mod.rs"));
    assert!(
        events_mod.contains("mod order_placed;") && events_mod.contains("pub use order_placed::*;"),
        "{events_mod}"
    );
}

#[test]
fn an_event_without_a_subject_is_published_on_its_name_under_events() {
    let (_tmp, root) = bare_project();

    generated_stdout(&root, &EVENT);

    let event = read(&root.join("domain/acme/src/events/order_placed.rs"));
    assert!(
        event.contains("#[subject = \"events.order_placed\"]"),
        "{event}"
    );
}

#[test]
fn an_event_generated_into_a_domain_without_the_choice_adds_the_module_and_feature_and_reports_each()
 {
    let (_tmp, root) = bare_project();

    let stdout = generated_stdout(&root, &EVENT);

    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(
        lib.contains("#[cfg(feature = \"events\")]\npub mod events;\n"),
        "{lib}"
    );
    let manifest = read(&root.join("domain/acme/Cargo.toml"));
    assert!(
        manifest.contains("events = [\"fundamental/nats\"]"),
        "{manifest}"
    );
    assert!(
        stdout.contains("added the `events` module to domain_acme")
            && stdout.contains("added the `events` feature to domain_acme"),
        "{stdout}"
    );
}

#[test]
fn an_event_generated_into_a_domain_with_the_choice_adds_nothing() {
    let (_tmp, root) = new_project("acme", &["--yes", "--with", "events"]);

    let stdout = generated_stdout(&root, &EVENT);

    assert!(!stdout.contains("added "), "{stdout}");
}

#[test]
fn an_event_generated_for_a_worker_app_is_added_to_its_message_mount_list() {
    let (_tmp, root) = worker_project();

    let stdout = generated_stdout(&root, &["event", "order_placed", "--app", "main"]);

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains(
            "fundamental::mount_messages! { domain_acme::events::Hello, domain_acme::events::OrderPlaced }\n"
        ),
        "{lib}"
    );
    assert!(
        stdout.contains(
            "added domain_acme::events::OrderPlaced to `mount_messages!` in apps/main/src/lib.rs"
        ) && !stdout.contains("subscribe to it —"),
        "{stdout}"
    );
}

#[test]
fn an_unattended_event_without_an_app_edits_no_app_and_prints_the_mount_line() {
    let (_tmp, root) = worker_project();
    let before = read(&root.join("apps/main/src/lib.rs"));

    let stdout = generated_stdout(&root, &EVENT);

    assert_eq!(read(&root.join("apps/main/src/lib.rs")), before);
    assert!(
        stdout.contains("mount_messages! { domain_acme::events::OrderPlaced }"),
        "{stdout}"
    );
}

#[test]
fn an_event_for_an_app_without_a_worker_warns_and_prints_the_line() {
    let (_tmp, root) = api_project();
    let before = read(&root.join("apps/main/src/lib.rs"));

    let stdout = generated_stdout(&root, &["event", "order_placed", "--app", "main"]);

    assert_eq!(read(&root.join("apps/main/src/lib.rs")), before);
    assert!(
        stdout.contains("warning:")
            && stdout.contains("no surface that serves the new event")
            && stdout.contains("fundamental::mount_messages! { domain_acme::events::OrderPlaced }"),
        "{stdout}"
    );
}

#[test]
fn an_event_for_an_app_that_does_not_exist_is_refused_and_writes_nothing() {
    let (_tmp, root) = worker_project();
    let before = snapshot(&root);

    let out = run_in(
        &root,
        &["generate", "event", "order_placed", "--app", "nope"],
    );

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("CLI_009"), "{stderr}");
    assert_eq!(snapshot(&root), before);
}

#[test]
fn generate_event_refuses_to_overwrite_an_existing_event() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    assert_refuses_to_overwrite(
        &root,
        &["generate", "event", "order_placed"],
        "domain/acme/src/events/order_placed.rs",
    );
}

#[test]
fn generate_event_takes_no_force_flag() {
    assert_takes_no_force_flag(&["generate", "event", "order_placed", "--force"]);
}

/// Runs `fun <args>` in a library-only project and asserts the root `Cargo.toml` still patches no
/// crate and the output names no `sqlx-sqlite` patch.
fn assert_adds_no_patch(args: &[&str]) {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let out = run_in(&root, args);
    assert!(out.status.success(), "fun {args:?} failed: {out:?}");

    let manifest = read(&root.join("Cargo.toml"));
    assert!(!manifest.contains("[patch"), "{manifest}");
    assert!(!manifest.contains("sqlx-sqlite"), "{manifest}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("sqlx-sqlite"), "{stdout}");
}

#[test]
fn generating_an_event_into_a_domain_without_events_adds_no_patch() {
    assert_adds_no_patch(&["generate", "event", "order_placed"]);
}

#[test]
fn generating_a_projection_into_a_domain_without_the_sync_server_adds_no_patch() {
    assert_adds_no_patch(&["generate", "projection", "summary", "--source", "Message"]);
}

#[test]
fn generating_a_slice_into_a_domain_without_the_sync_server_adds_no_patch() {
    assert_adds_no_patch(&["generate", "slice", "mine"]);
}

#[test]
fn generating_a_sql_model_into_a_domain_without_the_sql_feature_adds_no_patch() {
    assert_adds_no_patch(&["generate", "model", "Post", "--db", "sql"]);
}

#[test]
fn generating_an_action_adds_no_patch() {
    assert_adds_no_patch(&["generate", "action", "greet"]);
}

#[test]
fn generating_a_cql_model_adds_no_patch() {
    assert_adds_no_patch(&["generate", "model", "Post", "--db", "cql"]);
}

#[test]
fn an_event_subject_with_a_wildcard_is_refused_and_writes_nothing() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    let before = snapshot(&root);

    let out = run_in(
        &root,
        &["generate", "event", "order_placed", "--subject", "shop.*"],
    );

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error[CLI_096]") && stderr.contains("shop.*"),
        "{stderr}"
    );
    assert_eq!(snapshot(&root), before);
}

#[test]
fn generate_event_writes_into_the_domain_named_by_the_flag() {
    let (_tmp, root) = several_domains_project();

    generated_stdout(&root, &["event", "order_placed", "--domain", "billing"]);

    assert!(
        root.join("domain/billing/src/events/order_placed.rs")
            .is_file()
    );
    assert!(!root.join("domain/acme/src/events").exists());
}

#[test]
fn an_event_already_declared_as_a_public_module_is_not_declared_again() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    let events = root.join("domain/acme/src/events");
    fs::create_dir_all(&events).unwrap();
    fs::write(
        events.join("mod.rs"),
        "//! Events.\npub mod order_placed;\n",
    )
    .unwrap();

    generated_stdout(&root, &["event", "order_placed"]);

    let module = read(&events.join("mod.rs"));
    assert_eq!(
        module,
        "//! Events.\npub mod order_placed;\npub use order_placed::*;\n"
    );
}

#[test]
fn an_unattended_generate_event_refuses_to_choose_among_several_domains() {
    let (_tmp, root) = several_domains_project();

    let out = run_in(&root, &["generate", "event", "order_placed"]);

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_053") && stderr.contains("acme, billing"),
        "{stderr}"
    );
}

#[test]
fn an_event_is_generated_into_the_single_domain_crate_of_an_older_project() {
    let (_tmp, root) = single_domain_project();

    let stdout = generated_stdout(&root, &EVENT);

    assert!(root.join("domain/src/events/order_placed.rs").is_file());
    assert!(
        stdout.contains("mount_messages! { domain::events::OrderPlaced }"),
        "{stdout}"
    );
}

#[test]
fn a_new_worker_project_keeps_its_sample_message_in_the_domain() {
    let (_tmp, root) = worker_project();

    let hello = read(&root.join("domain/acme/src/events/hello.rs"));
    assert!(
        hello.contains("#[subject = \"events.hello\"]\npub struct Hello {"),
        "{hello}"
    );
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(
        lib.contains("#[cfg(feature = \"events\")]\npub mod events;\n"),
        "{lib}"
    );
}

#[test]
fn a_new_worker_project_keeps_its_handler_in_the_app() {
    let (_tmp, root) = worker_project();

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains("fundamental::mount_messages! { domain_acme::events::Hello }")
            && lib.contains(
                "async fn on_hello(message: ReceivedMessage<domain_acme::events::Hello>)"
            )
            && !lib.contains("struct Hello"),
        "{lib}"
    );
    let app = read(&root.join("apps/main/Cargo.toml"));
    assert!(
        app.contains("domain_acme = { workspace = true, features = [\"server\", \"events\"] }"),
        "{app}"
    );
}

#[test]
fn an_app_added_with_a_worker_puts_its_sample_message_into_a_domain_without_events() {
    let (_tmp, root) = api_project();

    let out = run_in(
        &root,
        &["add", "app", "jobs", "--surfaces", "worker", "--yes"],
    );

    assert!(out.status.success(), "{out:?}");
    assert!(root.join("domain/acme/src/events/hello.rs").is_file());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("added the `events` module to domain_acme")
            && stdout.contains("added the sample message `Hello` to domain_acme"),
        "{stdout}"
    );
}

#[test]
fn a_worker_surface_added_to_an_app_puts_its_sample_message_into_the_domain() {
    let (_tmp, root) = api_project();

    let out = run_in(&root, &["add", "surface", "worker", "--app", "main"]);

    assert!(out.status.success(), "{out:?}");
    assert!(root.join("domain/acme/src/events/hello.rs").is_file());
    let app = read(&root.join("apps/main/Cargo.toml"));
    assert!(
        app.contains("domain_acme = { workspace = true, features = [\"events\", \"server\"] }"),
        "{app}"
    );
}

#[test]
fn an_event_wired_into_an_app_that_does_not_ask_for_events_makes_it_ask() {
    let (_tmp, root) = worker_project();
    let app_toml = root.join("apps/main/Cargo.toml");
    let older = read(&app_toml).replace(
        "features = [\"server\", \"events\"]",
        "features = [\"server\"]",
    );
    fs::write(&app_toml, older).unwrap();

    let stdout = generated_stdout(&root, &["event", "order_placed", "--app", "main"]);

    assert!(
        read(&app_toml)
            .contains("domain_acme = { workspace = true, features = [\"events\", \"server\"] }"),
        "{}",
        read(&app_toml)
    );
    assert!(
        stdout.contains("asked for `domain_acme/events` in apps/main/Cargo.toml"),
        "{stdout}"
    );
}

#[test]
fn an_event_wired_into_an_app_that_asks_for_events_leaves_its_manifest() {
    let (_tmp, root) = worker_project();
    let before = read(&root.join("apps/main/Cargo.toml"));

    generated_stdout(&root, &["event", "order_placed", "--app", "main"]);

    assert_eq!(read(&root.join("apps/main/Cargo.toml")), before);
}

#[test]
fn an_event_wired_into_a_worker_app_builds() {
    let (_tmp, root) = worker_project();
    generated_stdout(
        &root,
        &[
            "event",
            "order_placed",
            "--subject",
            "shop.orders.placed",
            "--app",
            "main",
        ],
    );
    point_at_local_repo(&root);

    let server = cargo_in_generated(&root, &["clippy", "-p", "main", "--", "-D", "warnings"]);
    assert!(
        server.status.success(),
        "the worker app mounting the generated event must compile clean:\n{}",
        String::from_utf8_lossy(&server.stderr)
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
        "the domain with the event must still compile for the browser:\n{}",
        String::from_utf8_lossy(&browser.stderr)
    );
}

const NAMESPACE: [&str; 2] = ["namespace", "document"];

/// `fun add authz` run in the project at `root` for the app `app`; what it printed.
///
/// # Panics
/// If the run fails.
fn added_authz(root: &Path, app: &str) -> String {
    let out = run_in(root, &["add", "authz", "--app", app]);
    assert!(
        out.status.success(),
        "add authz --app {app} failed: {out:?}"
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn generate_namespace_writes_one_file_with_a_namespace() {
    let (_tmp, root) = bare_project();

    generated_stdout(&root, &NAMESPACE);

    let namespace = read(&root.join("domain/acme/src/authz/document.rs"));
    assert!(
        namespace.contains("#[derive(Namespace)]\npub enum Document {"),
        "{namespace}"
    );
    let authz_mod = read(&root.join("domain/acme/src/authz/mod.rs"));
    assert!(
        authz_mod.contains("mod document;") && authz_mod.contains("pub use document::*;"),
        "{authz_mod}"
    );
}

#[test]
fn a_namespace_generated_into_a_domain_without_the_choice_adds_the_module_and_feature_and_reports_each()
 {
    let (_tmp, root) = bare_project();

    let stdout = generated_stdout(&root, &NAMESPACE);

    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(
        lib.contains("#[cfg(feature = \"authz\")]\npub mod authz;\n"),
        "{lib}"
    );
    let manifest = read(&root.join("domain/acme/Cargo.toml"));
    assert!(
        manifest.contains("authz = [\"fundamental/authz-schema\"]"),
        "{manifest}"
    );
    assert!(
        stdout.contains("added the `authz` module to domain_acme")
            && stdout.contains("added the `authz` feature to domain_acme"),
        "{stdout}"
    );
}

#[test]
fn a_namespace_generated_into_a_domain_with_the_choice_adds_nothing() {
    let (_tmp, root) = new_project("acme", &["--yes", "--with", "authz"]);

    let stdout = generated_stdout(&root, &NAMESPACE);

    assert!(!stdout.contains("added "), "{stdout}");
}

#[test]
fn generate_namespace_refuses_to_overwrite_an_existing_namespace() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    assert_refuses_to_overwrite(
        &root,
        &["generate", "namespace", "document"],
        "domain/acme/src/authz/document.rs",
    );
}

#[test]
fn generate_namespace_takes_no_force_flag() {
    assert_takes_no_force_flag(&["generate", "namespace", "document", "--force"]);
}

#[test]
fn generate_namespace_writes_into_the_domain_named_by_the_flag() {
    let (_tmp, root) = several_domains_project();

    generated_stdout(&root, &["namespace", "document", "--domain", "billing"]);

    assert!(root.join("domain/billing/src/authz/document.rs").is_file());
    assert!(!root.join("domain/acme/src/authz").exists());
}

#[test]
fn an_unattended_generate_namespace_refuses_to_choose_among_several_domains() {
    let (_tmp, root) = several_domains_project();

    let out = run_in(&root, &["generate", "namespace", "document"]);

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_053") && stderr.contains("acme, billing"),
        "{stderr}"
    );
}

#[test]
fn a_namespace_with_an_invalid_name_is_refused_and_writes_nothing() {
    let (_tmp, root) = bare_project();
    let before = snapshot(&root);

    let out = run_in(&root, &["generate", "namespace", "Not A Name"]);

    assert!(!out.status.success(), "{out:?}");
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_namespace_is_generated_into_the_single_domain_crate_of_an_older_project() {
    let (_tmp, root) = single_domain_project();

    let stdout = generated_stdout(&root, &NAMESPACE);

    assert!(root.join("domain/src/authz/document.rs").is_file());
    assert!(stdout.contains("domain::authz::Document"), "{stdout}");
}

#[test]
fn a_namespace_for_an_app_with_an_assembled_schema_is_added_to_it() {
    let (_tmp, root) = api_project();
    added_authz(&root, "main");

    let stdout = generated_stdout(&root, &["namespace", "document", "--app", "main"]);

    let authz = read(&root.join("apps/main/src/authz.rs"));
    assert!(
        authz.contains("    assemble_schema! { domain_acme::authz::Document }\n"),
        "{authz}"
    );
    assert!(
        stdout.contains(
            "added domain_acme::authz::Document to `assemble_schema!` in apps/main/src/authz.rs"
        ),
        "{stdout}"
    );
}

#[test]
fn a_namespace_wired_into_an_app_makes_it_ask_the_domain_for_authz() {
    let (_tmp, root) = api_project();
    added_authz(&root, "main");

    generated_stdout(&root, &["namespace", "document", "--app", "main"]);

    let app = read(&root.join("apps/main/Cargo.toml"));
    assert!(
        app.contains("domain_acme = { workspace = true, features = [\"authz\", \"server\"] }"),
        "{app}"
    );
}

#[test]
fn a_namespace_for_an_app_without_an_assembled_schema_prints_the_line_and_says_to_add_authz() {
    let (_tmp, root) = api_project();
    let before = snapshot(&root.join("apps"));

    let stdout = generated_stdout(&root, &["namespace", "document", "--app", "main"]);

    assert_eq!(snapshot(&root.join("apps")), before);
    assert!(
        stdout.contains("assemble_schema! { domain_acme::authz::Document }")
            && stdout.contains("fun add authz --app main"),
        "{stdout}"
    );
}

#[test]
fn an_unattended_namespace_without_an_app_edits_no_app_and_prints_the_line() {
    let (_tmp, root) = api_project();
    added_authz(&root, "main");
    let before = snapshot(&root.join("apps"));

    let stdout = generated_stdout(&root, &NAMESPACE);

    assert_eq!(snapshot(&root.join("apps")), before);
    assert!(
        stdout.contains("assemble_schema! { domain_acme::authz::Document }"),
        "{stdout}"
    );
}

#[test]
fn a_namespace_for_an_app_that_does_not_exist_is_refused_and_writes_nothing() {
    let (_tmp, root) = api_project();
    let before = snapshot(&root);

    let out = run_in(
        &root,
        &["generate", "namespace", "document", "--app", "nope"],
    );

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("CLI_009"), "{stderr}");
    assert_eq!(snapshot(&root), before);
}

#[test]
fn add_authz_assembles_the_namespaces_of_the_apps_domain() {
    let (_tmp, root) = api_project();
    generated_stdout(&root, &["namespace", "user"]);
    generated_stdout(&root, &NAMESPACE);

    added_authz(&root, "main");

    let authz = read(&root.join("apps/main/src/authz.rs"));
    assert!(
        authz.contains(
            "    assemble_schema! { domain_acme::authz::Document, domain_acme::authz::User }\n"
        ),
        "{authz}"
    );
}

#[test]
fn add_authz_declares_no_namespace_type_in_the_app() {
    let (_tmp, root) = api_project();
    generated_stdout(&root, &NAMESPACE);

    added_authz(&root, "main");

    let authz = read(&root.join("apps/main/src/authz.rs"));
    assert!(
        !authz.contains("derive(Namespace)") && !authz.contains("enum "),
        "{authz}"
    );
}

#[test]
fn add_authz_writes_the_engine_wiring() {
    let (_tmp, root) = api_project();

    added_authz(&root, "main");

    let authz = read(&root.join("apps/main/src/authz.rs"));
    assert!(
        authz.contains("pub fn authorizer<S: TupleStore + 'static>(store: S)")
            && authz.contains("impl HasAuthorizer for AppState"),
        "{authz}"
    );
}

#[test]
fn add_authz_without_namespaces_assembles_an_empty_list() {
    let (_tmp, root) = api_project();

    added_authz(&root, "main");

    let authz = read(&root.join("apps/main/src/authz.rs"));
    assert!(authz.contains("    assemble_schema! {}\n"), "{authz}");
}

#[test]
fn add_authz_declares_the_module_in_the_app() {
    let (_tmp, root) = api_project();

    added_authz(&root, "main");

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(lib.contains("\npub mod authz;\n"), "{lib}");
}

#[test]
fn add_authz_turns_on_the_frameworks_authorization_and_asks_the_domain_for_its_namespaces() {
    let (_tmp, root) = api_project();
    generated_stdout(&root, &NAMESPACE);

    let stdout = added_authz(&root, "main");

    let app = read(&root.join("apps/main/Cargo.toml"));
    assert!(
        app.contains(
            "fundamental = { workspace = true, features = [\"app\", \"api\", \"authz\"] }"
        ) && app.contains("domain_acme = { workspace = true, features = [\"authz\", \"server\"] }"),
        "{app}"
    );
    assert!(
        stdout.contains("asked for `domain_acme/authz` in apps/main/Cargo.toml"),
        "{stdout}"
    );
}

#[test]
fn add_authz_asks_every_contributing_domain_for_authz() {
    let (_tmp, root) = api_project();
    let added = run_in(
        &root,
        &["add", "domain", "billing", "--app", "main", "--yes"],
    );
    assert!(added.status.success(), "add domain failed: {added:?}");
    generated_stdout(&root, &["namespace", "document", "--domain", "acme"]);
    generated_stdout(&root, &["namespace", "invoice", "--domain", "billing"]);

    let stdout = added_authz(&root, "main");

    let app = read(&root.join("apps/main/Cargo.toml"));
    let asks = |key: &str| {
        app.lines()
            .any(|line| line.starts_with(&format!("{key} = ")) && line.contains("\"authz\""))
    };
    assert!(asks("domain_acme") && asks("domain_billing"), "{app}");
    assert!(
        stdout.contains("asked for `domain_acme/authz` in apps/main/Cargo.toml")
            && stdout.contains("asked for `domain_billing/authz` in apps/main/Cargo.toml"),
        "{stdout}"
    );
}

#[test]
fn add_authz_reports_only_the_edits_it_made() {
    let (_tmp, root) = api_project();
    let manifest = root.join("apps/main/Cargo.toml");
    let asked = read(&manifest).replace(
        "features = [\"app\", \"api\"]",
        "features = [\"app\", \"api\", \"authz\"]",
    );
    assert!(asked.contains("\"authz\""), "{asked}");
    fs::write(&manifest, asked).unwrap();
    let lib = root.join("apps/main/src/lib.rs");
    fs::write(&lib, format!("{}\npub mod authz;\n", read(&lib))).unwrap();

    let stdout = added_authz(&root, "main");

    assert!(
        !stdout.contains("asked for `fundamental/authz`")
            && !stdout.contains("declared `pub mod authz;`"),
        "{stdout}"
    );
}

#[test]
fn add_authz_gates_the_module_on_the_server_build_of_a_web_app() {
    let (_tmp, root) = new_project("acme", &["--surfaces", "web", "--yes"]);
    generated_stdout(&root, &NAMESPACE);

    added_authz(&root, "main");

    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(
        lib.contains("#[cfg(feature = \"ssr\")]\npub mod authz;\n"),
        "{lib}"
    );
    let app = read(&root.join("apps/main/Cargo.toml"));
    let ssr = app
        .lines()
        .find(|line| line.starts_with("ssr = "))
        .unwrap_or_else(|| panic!("no ssr feature: {app}"));
    assert!(
        ssr.contains("\"fundamental/authz\"") && ssr.contains("\"domain_acme/authz\""),
        "{ssr}"
    );
}

#[test]
fn add_authz_refuses_to_overwrite_the_apps_authz_module() {
    let (_tmp, root) = api_project();
    added_authz(&root, "main");
    let authz = root.join("apps/main/src/authz.rs");
    fs::write(&authz, "// edited by hand\n").unwrap();
    let before = snapshot(&root);

    let out = run_in(&root, &["add", "authz", "--app", "main"]);

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_097") && stderr.contains("apps/main/src/authz.rs"),
        "{stderr}"
    );
    assert_eq!(snapshot(&root), before);
}

#[test]
fn add_authz_for_an_app_that_does_not_exist_is_refused_and_writes_nothing() {
    let (_tmp, root) = api_project();
    let before = snapshot(&root);

    let out = run_in(&root, &["add", "authz", "--app", "nope"]);

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("CLI_009"), "{stderr}");
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_namespace_assembled_by_add_authz_builds() {
    let (_tmp, root) = api_project();
    generated_stdout(&root, &["namespace", "user"]);
    added_authz(&root, "main");
    generated_stdout(&root, &["namespace", "document", "--app", "main"]);
    let document = root.join("domain/acme/src/authz/document.rs");
    let related = read(&document)
        .replace(
            "use fundamental::Namespace;\n",
            "use fundamental::Namespace;\n\nuse super::User;\n",
        )
        .replace(
            "pub enum Document {\n",
            "pub enum Document {\n    /// Direct owners of the document.\n    #[relation(direct(User))]\n    Owner,\n",
        );
    fs::write(&document, related).unwrap();
    point_at_local_repo(&root);

    let server = cargo_in_generated(&root, &["clippy", "-p", "main", "--", "-D", "warnings"]);
    assert!(
        server.status.success(),
        "the app assembling the generated namespaces must compile clean:\n{}",
        String::from_utf8_lossy(&server.stderr)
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
        "the domain with namespaces must still compile for the browser:\n{}",
        String::from_utf8_lossy(&browser.stderr)
    );
}

/// The domain's source-language file.
const MESSAGES: &str = "domain/acme/locales/en/messages.mf2";

fn messages_project() -> (TempDir, PathBuf) {
    new_project("acme", &["--yes", "--with", "messages"])
}

#[test]
fn generate_message_adds_it_to_the_source_language_file() {
    let (_tmp, root) = messages_project();

    generated_stdout(&root, &["message", "panel.save_for_owner"]);

    assert_eq!(
        read(&root.join(MESSAGES)),
        "@locale en\n---\n[panel]\nsave_for_owner = Save for owner\n"
    );
}

#[test]
fn generate_message_says_the_text_it_is_given() {
    let (_tmp, root) = messages_project();

    generated_stdout(&root, &["message", "greeting", "--text", "Hello {$name}"]);

    assert!(
        read(&root.join(MESSAGES)).contains("\ngreeting = Hello {$name}\n"),
        "{}",
        read(&root.join(MESSAGES))
    );
}

#[test]
fn a_second_message_of_a_section_joins_it() {
    let (_tmp, root) = messages_project();
    generated_stdout(&root, &["message", "panel.save"]);

    generated_stdout(&root, &["message", "panel.cancel"]);

    assert_eq!(
        read(&root.join(MESSAGES)),
        "@locale en\n---\n[panel]\nsave = Save\ncancel = Cancel\n"
    );
}

#[test]
fn a_generated_message_is_printed_by_the_function_it_becomes() {
    let (_tmp, root) = messages_project();

    let stdout = generated_stdout(&root, &["message", "panel.save_for_owner"]);

    assert!(
        stdout.contains("domain/acme/locales/en/messages.mf2")
            && stdout.contains("domain_acme::m::panel::save_for_owner"),
        "{stdout}"
    );
}

#[test]
fn a_message_with_a_keyword_part_is_printed_by_its_raw_identifier() {
    let (_tmp, root) = messages_project();

    let stdout = generated_stdout(&root, &["message", "panel.type"]);

    assert!(stdout.contains("domain_acme::m::panel::r#type"), "{stdout}");
}

#[test]
fn a_message_with_a_path_keyword_part_is_refused_and_writes_nothing() {
    let (_tmp, root) = messages_project();
    let before = snapshot(&root);

    let out = run_in(&root, &["generate", "message", "panel.self"]);

    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("CLI_099"),
        "{out:?}"
    );
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_message_generated_into_a_domain_with_the_choice_adds_nothing() {
    let (_tmp, root) = messages_project();

    let stdout = generated_stdout(&root, &["message", "panel.save"]);

    assert!(!stdout.contains("added "), "{stdout}");
}

#[test]
fn a_message_generated_into_a_domain_without_the_choice_sets_up_its_messages_and_reports_each() {
    let (_tmp, root) = bare_project();

    let stdout = generated_stdout(&root, &["message", "panel.save"]);

    assert_eq!(
        read(&root.join(MESSAGES)),
        "@locale en\n---\n[panel]\nsave = Save\n"
    );
    assert!(
        read(&root.join("domain/acme/build.rs"))
            .contains("fundamental_messages_build::generate();")
    );
    let lib = read(&root.join("domain/acme/src/lib.rs"));
    assert!(
        lib.contains("\nfundamental::messages::messages!();\n"),
        "{lib}"
    );
    let manifest = read(&root.join("domain/acme/Cargo.toml"));
    assert!(
        manifest.contains("fundamental = { workspace = true, features = [\"messages\"] }")
            && manifest.contains("[build-dependencies]\nfundamental_messages_build = { git = "),
        "{manifest}"
    );
    for addition in [
        "added the messages directory `locales/en/messages.mf2` to domain_acme",
        "added the `build.rs` that builds its messages to domain_acme",
        "added the messages module `m` to domain_acme",
        "added the `fundamental` dependency with `messages` to domain_acme",
        "added the `fundamental_messages_build` build dependency to domain_acme",
    ] {
        assert!(stdout.contains(addition), "{addition}: {stdout}");
    }
}

#[test]
fn a_message_that_already_exists_is_refused_and_the_file_is_unchanged() {
    let (_tmp, root) = messages_project();
    generated_stdout(&root, &["message", "panel.save"]);
    let before = snapshot(&root);

    let out = run_in(
        &root,
        &["generate", "message", "panel.save", "--text", "Keep"],
    );

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_098") && stderr.contains("locales/en/messages.mf2"),
        "{stderr}"
    );
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_message_another_source_file_declares_is_refused() {
    let (_tmp, root) = messages_project();
    fs::write(
        root.join("domain/acme/locales/en/panel.mf2"),
        "@locale en\n---\n[panel]\nsave = Save\n",
    )
    .unwrap();
    let before = snapshot(&root);

    let out = run_in(&root, &["generate", "message", "panel.save"]);

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_098") && stderr.contains("panel.mf2"),
        "{stderr}"
    );
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_message_with_an_invalid_name_is_refused_and_writes_nothing() {
    let (_tmp, root) = bare_project();
    let before = snapshot(&root);

    let out = run_in(&root, &["generate", "message", "Panel.Save"]);

    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("CLI_099"),
        "{out:?}"
    );
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_message_whose_text_is_no_message_is_refused_and_writes_nothing() {
    let (_tmp, root) = bare_project();
    let before = snapshot(&root);

    let out = run_in(
        &root,
        &["generate", "message", "greeting", "--text", "Hello {oops"],
    );

    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("CLI_100"),
        "{out:?}"
    );
    assert_eq!(snapshot(&root), before);
}

#[test]
fn a_message_for_a_domain_whose_build_script_does_other_work_is_refused() {
    let (_tmp, root) = bare_project();
    fs::write(root.join("domain/acme/build.rs"), "fn main() {}\n").unwrap();
    let before = snapshot(&root);

    let out = run_in(&root, &["generate", "message", "panel.save"]);

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_101") && stderr.contains("build.rs"),
        "{stderr}"
    );
    assert_eq!(snapshot(&root), before);
}

#[test]
fn generate_message_writes_into_the_domain_named_by_the_flag() {
    let (_tmp, root) = several_domains_project();

    generated_stdout(&root, &["message", "panel.save", "--domain", "billing"]);

    assert!(
        root.join("domain/billing/locales/en/messages.mf2")
            .is_file()
    );
    assert!(!root.join("domain/acme/locales").exists());
}

#[test]
fn an_unattended_generate_message_refuses_to_choose_among_several_domains() {
    let (_tmp, root) = several_domains_project();

    let out = run_in(&root, &["generate", "message", "panel.save"]);

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_053") && stderr.contains("acme, billing"),
        "{stderr}"
    );
}

#[test]
fn a_message_is_generated_into_the_single_domain_crate_of_an_older_project() {
    let (_tmp, root) = single_domain_project();

    let stdout = generated_stdout(&root, &["message", "panel.save"]);

    assert!(root.join("domain/locales/en/messages.mf2").is_file());
    assert!(stdout.contains("domain::m::panel::save"), "{stdout}");
}

#[test]
fn generate_message_mounts_nothing_in_an_app() {
    let (_tmp, root) = api_project();
    let app = read(&root.join("apps/main/src/lib.rs"));
    let manifest = read(&root.join("apps/main/Cargo.toml"));

    generated_stdout(&root, &["message", "panel.save"]);

    assert_eq!(read(&root.join("apps/main/src/lib.rs")), app);
    assert_eq!(read(&root.join("apps/main/Cargo.toml")), manifest);
}

#[test]
fn messages_check_passes_on_a_domain_with_messages() {
    let (_tmp, root) = messages_project();

    let out = Command::new(env!("CARGO_BIN_EXE_fun"))
        .args(["messages", "check"])
        .env_remove("CI")
        .env("CARGO_NET_OFFLINE", "true")
        .current_dir(&root)
        .output()
        .expect("spawn fun");

    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("domain_acme: complete"), "{stdout}");
}

#[test]
fn a_generated_message_builds_and_is_said_by_its_function() {
    let (_tmp, root) = messages_project();
    generated_stdout(
        &root,
        &["message", "panel.greeting", "--text", "Hello {$name}"],
    );
    point_at_local_repo(&root);
    let tests = root.join("domain/acme/tests");
    fs::create_dir_all(&tests).unwrap();
    fs::write(
        tests.join("says.rs"),
        "//! The generated message is said by its function.\n\n\
         #[test]\n\
         fn the_greeting_says_the_name() {\n\
         \x20   assert_eq!(domain_acme::m::panel::greeting(\"Ada\").format_in(\"en\"), \"Hello Ada\");\n\
         }\n",
    )
    .unwrap();

    let said = cargo_in_generated(&root, &["test", "-p", "domain_acme"]);
    assert!(
        said.status.success(),
        "the generated message must build and be said:\n{}",
        String::from_utf8_lossy(&said.stderr)
    );
    let clean = cargo_in_generated(
        &root,
        &["clippy", "-p", "domain_acme", "--", "-D", "warnings"],
    );
    assert!(
        clean.status.success(),
        "the domain with messages must compile clean:\n{}",
        String::from_utf8_lossy(&clean.stderr)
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
        "the domain with messages must still compile for the browser:\n{}",
        String::from_utf8_lossy(&browser.stderr)
    );
    let checked = run_in(&root, &["messages", "check"]);
    assert!(checked.status.success(), "{checked:?}");
}

#[test]
fn a_message_generated_into_a_bare_domain_builds_native_and_for_the_browser() {
    let (_tmp, root) = bare_project();
    generated_stdout(&root, &["message", "panel.save"]);
    point_at_local_repo(&root);

    assert_cargo_check(&root, &["check", "-p", "domain_acme"], "the native target");
    assert_cargo_check(
        &root,
        &[
            "check",
            "-p",
            "domain_acme",
            "--target",
            "wasm32-unknown-unknown",
        ],
        "the browser",
    );
}

/// `fun generate model <args> --db typeql` in `root`, which must succeed; its stdout.
fn generate_typedb(root: &Path, args: &[&str]) -> String {
    let mut all = vec!["generate", "model"];
    all.extend_from_slice(args);
    all.extend_from_slice(&["--db", "typeql"]);
    let out = run_in(root, &all);
    assert!(
        out.status.success(),
        "generate model {args:?} failed: {out:?}"
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn generate_model_writes_a_typedb_entity_its_registry_and_its_test() {
    let (_tmp, root) = new_project("acme", &["--yes"]);

    let stdout = generate_typedb(
        &root,
        &["Person", "-f", "name:String", "-f", "email:String@unique"],
    );

    let model = read(&root.join("domain/acme/src/models/person.rs"));
    assert!(model.contains("pub struct PersonId(pub Uuid);"), "{model}");
    assert!(
        model.contains("    #[entity(id)]\n    pub id: PersonId,\n"),
        "{model}"
    );
    assert!(
        model.contains("    #[entity(unique)]\n    pub email: String,\n"),
        "{model}"
    );
    let models = read(&root.join("domain/acme/src/models/mod.rs"));
    assert!(models.contains("pub mod person;"), "{models}");
    assert!(
        models.contains("#[cfg(feature = \"typeql\")]\npub mod typedb;"),
        "{models}"
    );
    let registry = read(&root.join("domain/acme/src/models/typedb.rs"));
    assert!(
        registry.contains("use super::person::Person;\n"),
        "{registry}"
    );
    assert!(
        registry.contains("    schema.entity::<Person>()\n"),
        "{registry}"
    );
    let cargo = read(&root.join("domain/acme/Cargo.toml"));
    assert_engine_capability(&cargo, "typeql");
    assert!(
        cargo.contains("[dev-dependencies]\nfundamental = { workspace = true, features = [\"typeql-memory\"] }\ntokio = { workspace = true, features = [\"rt-multi-thread\", \"macros\"] }\n"),
        "{cargo}"
    );
    let test = read(&root.join("domain/acme/tests/person.rs"));
    assert!(test.contains("#![cfg(feature = \"typeql\")]"), "{test}");
    assert!(
        test.contains("async fn a_person_is_stored_and_read_back()"),
        "{test}"
    );
    assert!(
        !root.join("domain/acme/migrations").exists(),
        "a TypeDB migration is generated from the models, never stubbed"
    );
    assert!(
        stdout.contains("fun migrate generate create_person"),
        "{stdout}"
    );
    assert!(
        stdout.contains("cargo test -p domain_acme --features typeql --test person"),
        "{stdout}"
    );
}

#[test]
fn generate_model_writes_a_typedb_relation_whose_players_play_its_roles() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    generate_typedb(&root, &["Person", "-f", "name:String"]);
    generate_typedb(&root, &["Company"]);

    generate_typedb(
        &root,
        &[
            "Employment",
            "--role",
            "employee:Person",
            "--role",
            "employer:Company",
            "-f",
            "since:i64",
        ],
    );

    let relation = read(&root.join("domain/acme/src/models/employment.rs"));
    assert!(
        relation.contains("    #[relation(role(Person))]\n    pub employee: PersonId,\n"),
        "{relation}"
    );
    assert!(
        relation.contains("    #[relation(role(Company))]\n    pub employer: CompanyId,\n"),
        "{relation}"
    );
    let person = read(&root.join("domain/acme/src/models/person.rs"));
    assert!(
        person.contains(
            "#[entity(plays(super::employment::Employment::employee))]\npub struct Person {"
        ),
        "{person}"
    );
    let company = read(&root.join("domain/acme/src/models/company.rs"));
    assert!(
        company.contains(
            "#[entity(plays(super::employment::Employment::employer))]\npub struct Company {"
        ),
        "{company}"
    );
    let registry = read(&root.join("domain/acme/src/models/typedb.rs"));
    assert!(
        registry.contains(
            "    schema\n        .entity::<Person>()\n        .entity::<Company>()\n        .relation::<Employment>()\n}"
        ),
        "{registry}"
    );
    let test = read(&root.join("domain/acme/tests/employment.rs"));
    assert!(
        test.contains("pool.repository::<Person>().insert(&employee).await?;"),
        "{test}"
    );
}

#[test]
fn generate_model_refuses_a_role_whose_player_is_no_entity_and_writes_nothing() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    let before = snapshot(&root);

    let out = run_in(
        &root,
        &[
            "generate",
            "model",
            "Employment",
            "--db",
            "typeql",
            "--role",
            "employee:Person",
        ],
    );

    assert!(
        !out.status.success(),
        "an unknown player must fail: {out:?}"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_115"),
        "expected UnknownPlayer: {stderr}"
    );
    assert!(
        stderr.contains("fun generate model Person --db typeql"),
        "says how to make the player: {stderr}"
    );
    assert_eq!(
        snapshot(&root),
        before,
        "a refused relation wrote something"
    );
}

#[test]
fn generate_model_refuses_a_role_for_a_table_engine_and_writes_nothing() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    let before = snapshot(&root);

    let out = run_in(
        &root,
        &[
            "generate",
            "model",
            "Employment",
            "--role",
            "employee:Person",
        ],
    );

    assert!(!out.status.success(), "a role on a sql model must fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("CLI_113"), "{stderr}");
    assert!(stderr.contains("--db typeql"), "{stderr}");
    assert_eq!(snapshot(&root), before, "a refused model wrote something");
}

#[test]
fn generate_slice_refuses_typedb_as_its_store_and_writes_nothing() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    let before = snapshot(&root);

    let out = run_in(&root, &["generate", "slice", "notes", "--db", "typeql"]);

    assert!(!out.status.success(), "a typeql slice must fail: {out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_112"),
        "expected NoSliceStore: {stderr}"
    );
    assert_eq!(snapshot(&root), before, "a refused slice wrote something");
}

#[test]
fn a_typedb_model_generated_twice_is_refused_and_registered_once() {
    let (_tmp, root) = new_project("acme", &["--yes"]);
    generate_typedb(&root, &["Person"]);
    let before = snapshot(&root);

    let out = run_in(&root, &["generate", "model", "Person", "--db", "typeql"]);

    assert!(!out.status.success(), "the model file is already there");
    assert_eq!(snapshot(&root), before, "a refused model wrote something");
}

#[test]
fn a_model_generated_into_an_app_wired_for_typedb_joins_the_apps_schema() {
    let (_tmp, root) = new_project("acme", &["--surfaces", "api", "--db", "typeql"]);
    let schema = root.join("apps/main/src/typedb.rs");
    assert!(
        read(&schema).contains("const REGISTRIES: &[fn(TypeqlSchema) -> TypeqlSchema] = &[];"),
        "{}",
        read(&schema)
    );

    let stdout = generate_typedb(&root, &["Person", "-f", "name:String"]);
    generate_typedb(&root, &["Company"]);

    assert!(
        read(&schema).contains("= &[domain_acme::models::typedb::register];"),
        "{}",
        read(&schema)
    );
    assert!(stdout.contains("apps/main/src/typedb.rs"), "{stdout}");
    assert!(!stdout.contains("is not wired for TypeDB"), "{stdout}");
}

#[test]
fn add_migrations_wires_an_app_for_typedb_once() {
    let (_tmp, root) = new_project("acme", &["--surfaces", "api"]);
    generate_typedb(&root, &["Person"]);

    let out = run_in(&root, &["add", "migrations", "--engine", "typeql"]);
    assert!(out.status.success(), "add migrations failed: {out:?}");

    let schema = read(&root.join("apps/main/src/typedb.rs"));
    assert!(
        schema.contains("= &[domain_acme::models::typedb::register];"),
        "the registry already there is listed: {schema}"
    );
    assert!(root.join("apps/main/src/bin/migrate.rs").is_file());
    assert!(root.join("apps/main/tests/migrations.rs").is_file());
    let lib = read(&root.join("apps/main/src/lib.rs"));
    assert!(lib.contains("pub mod typedb;"), "{lib}");
    let cargo = read(&root.join("apps/main/Cargo.toml"));
    for feature in ["typeql", "migrator", "observability"] {
        assert!(cargo.contains(&format!("\"{feature}\"")), "{cargo}");
    }
    let settings = read(&root.join("fun.toml"));
    assert!(
        settings.contains("[apps.main.database.typeql]"),
        "{settings}"
    );
    assert!(
        settings.contains("address = \"localhost:1729\""),
        "{settings}"
    );

    let once = snapshot(&root);
    let again = run_in(&root, &["add", "migrations", "--engine", "typeql"]);
    assert!(again.status.success(), "{again:?}");
    assert_eq!(snapshot(&root), once, "wiring twice changed something");
}

#[test]
fn add_migrations_refuses_typedb_for_an_app_with_no_server_binary() {
    let (_tmp, root) = new_project("acme", &["--surfaces", "native"]);
    let settings = read(&root.join("fun.toml"));
    let manifest = read(&root.join("apps/main/Cargo.toml"));

    let out = run_in(&root, &["add", "migrations", "--engine", "typeql"]);

    assert!(!out.status.success(), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("CLI_117"),
        "expected NoServerBinary: {stderr}"
    );
    assert!(!root.join("apps/main/src/typedb.rs").exists());
    assert!(!root.join("apps/main/src/bin").exists());
    assert_eq!(read(&root.join("fun.toml")), settings);
    assert_eq!(read(&root.join("apps/main/Cargo.toml")), manifest);
}

/// A project whose api app stores people, companies and their employments in TypeDB.
fn typedb_project(name: &str) -> (TempDir, PathBuf) {
    let (tmp, root) = new_project(name, &["--surfaces", "api", "--db", "typeql"]);
    generate_typedb(
        &root,
        &["Person", "-f", "name:String", "-f", "email:String@unique"],
    );
    generate_typedb(&root, &["Company", "-f", "name:String"]);
    generate_typedb(
        &root,
        &[
            "Employment",
            "--role",
            "employee:Person",
            "--role",
            "employer:Company",
            "-f",
            "since:i64",
        ],
    );
    point_at_local_repo(&root);
    (tmp, root)
}

#[test]
fn a_generated_typedb_project_compiles_and_generates_its_first_migration() {
    let (_tmp, root) = typedb_project("graph");
    let package = format!("domain_{}", "graph");

    assert_cargo_check(
        &root,
        &["check", "-p", &package],
        "the models without the engine",
    );
    assert_cargo_check(
        &root,
        &[
            "check",
            "-p",
            "main",
            "--bins",
            "--lib",
            "--test",
            "migrations",
        ],
        "the app, its migrate binary and its migrations test",
    );

    let generated = fun_in_generated(&root, &["migrate", "generate", "create_people"])
        .output()
        .expect("spawn fun migrate generate");
    assert!(
        generated.status.success(),
        "fun migrate generate failed:\n{}\n{}",
        String::from_utf8_lossy(&generated.stdout),
        String::from_utf8_lossy(&generated.stderr)
    );
    let migration = read(&root.join("apps/main/migrations/typeql/0001_create_people.up.tql"));
    for statement in ["entity person", "entity company", "relation employment"] {
        assert!(migration.contains(statement), "{migration}");
    }
    assert!(root.join("apps/main/migrations/schema.tql").is_file());
}

#[test]
fn a_generated_typedb_models_test_builds_and_passes_in_process() {
    let (_tmp, root) = typedb_project("memory");

    let out = cargo_in_generated(
        &root,
        &["test", "-p", "domain_memory", "--features", "typeql"],
    );

    assert!(
        out.status.success(),
        "the generated tests must pass:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    for test in [
        "a_person_is_stored_and_read_back",
        "a_company_is_stored_and_read_back",
        "an_employment_is_stored_and_read_back",
    ] {
        assert!(stdout.contains(test), "{test} did not run: {stdout}");
    }

    let linted = cargo_in_generated(
        &root,
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--features",
            "domain_memory/typeql",
            "--",
            "-D",
            "warnings",
        ],
    );
    assert!(
        linted.status.success(),
        "the generated models, tests and wiring are not clippy-clean:\n{}",
        String::from_utf8_lossy(&linted.stderr)
    );
}
