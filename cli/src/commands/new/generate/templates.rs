//! File-content templates for the scaffolded project, each a pure function of a [`ProjectPlan`].

use super::readability::{READABILITY_LINTS, READABILITY_THRESHOLDS};

use super::ProjectPlan;
use super::app_templates::{
    app_fn, ssr_gate, surface_items, typedb_declaration, web_surface_features,
};
use crate::commands::generate::MountedItem;
use crate::engine::Engine;
use crate::helpers::{
    DependencyTable, DomainCargoFeature, DomainContent, DomainDependency, FUNDAMENTAL_GIT,
    quoted_list,
};

/// The generated `main`'s tracing setup: `RUST_LOG`, else `info`; the caller imports `EnvFilter`.
pub(super) const TRACING_INIT: &str = "\x20   tracing_subscriber::fmt()\n\
     \x20       .with_env_filter(\n\
     \x20           EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(\"info\")),\n\
     \x20       )\n\
     \x20       .init();\n";

/// The project's `fun.toml`: its name and version, and the app's table when it has one.
pub(super) fn fun_toml(plan: &ProjectPlan) -> String {
    let mut out = format!("[project]\nname = \"{}\"\nversion = \"0.1.0\"\n", plan.name);
    if let Some(app) = app_manifest(plan) {
        out.push('\n');
        out.push_str(&app);
    }
    out
}

/// The app's table in `fun.toml`, or `None` for a project with no app.
pub(super) fn app_manifest(plan: &ProjectPlan) -> Option<String> {
    if !plan.has_app() {
        return None;
    }
    let app = &plan.app_name;
    let mut out = format!("[apps.{app}]\n");
    if plan.worker {
        out.push_str("worker = {}\n");
    }
    if plan.socket {
        out.push_str(&format!("socket = {{ port = {} }}\n", plan.socket_port));
    }
    if plan.api {
        out.push_str(&format!("api = {{ port = {} }}\n", plan.api_port));
    }
    if plan.sync {
        out.push_str(&format!("sync = {{ port = {} }}\n", plan.sync_port));
    }
    if plan.native {
        out.push_str("native = {}\n");
    }
    if plan.web {
        if plan.tailwind {
            out.push_str(&format!(
                "web = {{ port = {}, css_command = \"tailwindcss -i styles/input.css -o dist/app.css\" }}\n",
                plan.web_port
            ));
        } else {
            out.push_str(&format!("web = {{ port = {} }}\n", plan.web_port));
        }
    }
    for engine in &plan.databases {
        out.push_str(&database_stub(app, &plan.app_crate_name, engine));
    }
    Some(out)
}

/// An `[apps.<app>.database.<engine>]` block of [`Engine::scaffold_config`](crate::engine::Engine::scaffold_config)'s defaults.
fn database_stub(app: &str, db: &str, engine: &Engine) -> String {
    let key = engine.config_key();
    let mut out = format!("\n[apps.{app}.database.{key}]\n");
    for (field, value) in engine.scaffold_config(db) {
        out.push_str(&value.render_toml(field));
    }
    out
}

/// The root workspace `Cargo.toml`, declaring the shared dependencies once.
pub(super) fn workspace_cargo_toml(plan: &ProjectPlan) -> String {
    let mut members = vec![format!("\"{}\"", plan.scaffolded_domain().dir())];
    members.extend(
        plan.workspace_members()
            .into_iter()
            .map(|m| format!("\"{m}\"")),
    );
    let members = members.join(", ");
    let mut out = format!(
        "[workspace]\n\
         resolver = \"2\"\n\
         members = [{members}]\n\n\
         [workspace.dependencies]\n\
         fundamental = {{ git = \"{git}\" }}\n\
         tokio = {{ version = \"1\", features = [\"rt-multi-thread\", \"macros\", \"signal\"] }}\n\
         serde = {{ version = \"1\", features = [\"derive\"] }}\n\
         # `log` everywhere, so a crate built alone counts `cognitive_complexity` as the workspace does.\n\
         tracing = {{ version = \"0.1\", features = [\"log\"] }}\n\
         tracing-subscriber = {{ version = \"0.3\", features = [\"env-filter\"] }}\n\
         # The project's domain crates; a member names one with `{{ workspace = true }}`.\n\
         {domain}\n",
        git = FUNDAMENTAL_GIT,
        domain = plan.scaffolded_domain().workspace_dependency(),
    );
    if plan.native {
        out.push_str(
            "tauri = \"2\"\n\
             tauri-build = \"2\"\n\
             tauri-plugin = \"2\"\n",
        );
    }
    out.push_str(&readability_lints_toml());
    out.push_str(TEST_PROFILE);
    out
}

/// The workspace's readability lints, each at `warn`.
fn readability_lints_toml() -> String {
    let declared = |clippy: bool| -> String {
        READABILITY_LINTS
            .iter()
            .filter_map(|lint| match lint.strip_prefix("clippy::") {
                Some(name) if clippy => Some(format!("{name} = \"warn\"\n")),
                None if !clippy => Some(format!("{lint} = \"warn\"\n")),
                _ => None,
            })
            .collect()
    };
    let (rust, clippy) = (declared(false), declared(true));
    format!("\n[workspace.lints.rust]\n{rust}\n[workspace.lints.clippy]\n{clippy}")
}

/// The project's `clippy.toml`: each readability lint's bar.
pub(super) fn clippy_toml() -> String {
    let bars: String = READABILITY_THRESHOLDS
        .iter()
        .map(|(key, bar)| format!("{key} = {bar}\n"))
        .collect();
    bars
}

/// The dev profile, which tests inherit: dependencies optimised, the project's own crates not.
const TEST_PROFILE: &str = "\n\
     # Dependencies optimised, the project's crates for debugging; `test` inherits it.\n\
     [profile.dev.package.\"*\"]\n\
     opt-level = 2\n";

/// The project's `.config/nextest.toml`: parallel fast tests, the `agent` profile, and `release`.
pub(super) fn nextest_toml() -> String {
    "# A test that cannot keep to its own rows runs alone, named in an override that\n\
     # `fundamental_test_isolation` reads:\n\
     #\n\
     # [[profile.default.overrides]]\n\
     # filter = 'test(=staff::the_first_admin_is_bootstrapped_once)'\n\
     # threads-required = \"num-test-threads\"\n\
     #\n\
     # Tests in a `stack` or `browser` module run only with `--profile release`.\n\
     [profile.default]\n\
     test-threads = \"num-cpus\"\n\
     default-filter = \"not (test(/^stack::/) or test(/^browser::/))\"\n\
     \n\
     # What `fun test` runs, reporting to `target/nextest/agent/junit.xml`.\n\
     [profile.agent]\n\
     fail-fast = false\n\
     default-filter = \"not (test(/^stack::/) or test(/^browser::/))\"\n\
     \n\
     # Everything: the fast tests, the real stack and the browser.\n\
     [profile.release]\n\
     default-filter = \"all()\"\n\
     fail-fast = false\n\
     \n\
     [profile.agent.junit]\n\
     path = \"junit.xml\"\n"
        .to_string()
}

/// The root `.gitignore`.
pub(super) fn gitignore() -> String {
    // Unconditional, so `fun add surface native` needs no edit; `gen/` itself is committed.
    "/target\n\
     **/*.rs.bk\n\
     /fun.local.toml\n\
     apps/*/native/dist/\n\
     apps/*/native/gen/apple/build/\n\
     apps/*/native/gen/android/.gradle/\n\
     apps/*/native/gen/android/build/\n\
     apps/*/native/gen/android/app/build/\n\
     apps/*/native/platforms/.tauri/\n"
        .to_string()
}

/// The root `README.md`.
pub(super) fn readme(plan: &ProjectPlan) -> String {
    format!(
        "# {name}\n\n\
         Built with [Fundamental](https://github.com/sounds-global/fundamental).\n\n\
         ## Structure\n\n\
         The `{domain}/` crate (`{package}`) holds your shared model types; every app \
         depends on it. Run `fun generate model <Name>` to add a model there. Each surface \
         lives in its own `apps/<name>/` crate.\n\n\
         {typedb}\
         ## Building\n\n\
         This project depends on `fundamental` straight from its git repository, declared \
         once in the workspace `Cargo.toml` under `[workspace.dependencies]`. To build \
         against a local checkout instead, change that `git` line to a `path`.\n\n\
         ## Before you merge\n\n\
         Run `fun names check` beside your tests, in CI too. Each app commits a `names.lock` \
         listing the names of the jobs, slices and projections it mounts: pending jobs and \
         devices in the field know them by those names. `fun dev` and `fun build` add new \
         names to the file, and the check fails when the committed file is behind. A name in \
         the file that the app no longer mounts fails `cargo build`: pin it on the renamed \
         function with `name = \"…\"`, or list it in the mount macro's `retired = [\"…\"]`.\n",
        name = plan.name,
        domain = plan.scaffolded_domain().dir(),
        package = plan.scaffolded_domain().package(),
        typedb = readme_typedb(plan),
    )
}

/// The README's section on TypeDB, for a project whose app is wired for it.
fn readme_typedb(plan: &ProjectPlan) -> String {
    if plan.typedb_app().is_none() {
        return String::new();
    }
    format!(
        "## TypeDB\n\n\
         `fun generate model <Name> --db typeql -f name:String` adds an entity, and \
         `--role employee:Person` makes it a relation. Each is listed in its crate's \
         `models/typedb.rs`, which `apps/{app}/src/typedb.rs` builds the schema from. \
         `fun migrate generate <name>` writes the migration the models call for under \
         `apps/{app}/migrations/typeql/`, and `fun migrate apply` runs it. The app opens the \
         database itself when it serves, as it opens its SQL pools: its state takes the pool \
         from `served.typeql_pool(\"default\")`, and a test hands it one in memory with \
         `Served::with_typeql`. Once `fun.toml` declares the \
         project's `[local]` apexes, `fun local up` starts a local server holding the \
         database `[apps.{app}.database.typeql]` names; \
         its plain-text connection and `admin` sign-in are for this machine only.\n\n",
        app = plan.app_name,
    )
}

/// The domain crate's `Cargo.toml`: the dependencies and features of each chosen content, the
/// features the app and the plan's other apps ask of it, and, with models, each engine as a
/// feature `server` implies.
pub(super) fn domain_cargo_toml(plan: &ProjectPlan) -> String {
    let engines = domain_engines(plan);
    let mut requested = plan.domain_features();
    requested.extend(plan.asked_features.iter().copied());
    if !engines.is_empty() {
        requested.push(DomainCargoFeature::Server);
    }
    let (dependencies, features) = DomainContent::takes(plan.contents.as_slice(), requested);

    let mut out = format!(
        "[package]\n\
         name = \"{package}\"\n\
         version = \"0.1.0\"\n\
         edition = \"2024\"\n\n\
         [lints]\n\
         workspace = true\n",
        package = plan.scaffolded_domain().package(),
    );
    for (table, comment) in [
        (DependencyTable::Everywhere, ""),
        (
            DependencyTable::OffWasm,
            "# `#[action]` gates its route off the wasm target, so the action layer is native-only.\n",
        ),
        (
            DependencyTable::Build,
            "# The build script turns `locales/` into the typed messages module `m`.\n",
        ),
    ] {
        let listed: Vec<&DomainDependency> = dependencies
            .iter()
            .filter(|dependency| dependency.table() == table)
            .collect();
        let on_bases = table == DependencyTable::Everywhere && !plan.bases.is_empty();
        if listed.is_empty() && !on_bases {
            continue;
        }
        out.push_str(&format!("\n{comment}{}\n", table.header()));
        for dependency in listed {
            out.push_str(&dependency.line());
            out.push('\n');
        }
        if table == DependencyTable::Everywhere {
            out.push_str(&bases_lines(plan));
        }
    }
    if !features.is_empty() {
        out.push_str("\n[features]\n");
        out.push_str(&domain_features_toml(&features, &engines));
    }
    out
}

/// The domain crate's `[dependencies]` lines on the domains it depends on, each through the
/// workspace, which declares every one of them.
fn bases_lines(plan: &ProjectPlan) -> String {
    plan.bases
        .iter()
        .map(|base| format!("{} = {{ workspace = true }}\n", base.dependency_key()))
        .collect()
}

/// The engine features of the domain crate: one per database, when it holds models.
fn domain_engines(plan: &ProjectPlan) -> Vec<&'static str> {
    if !plan.contents.as_slice().contains(&DomainContent::Models) {
        return Vec::new();
    }
    // `#[derive(Model)]` emits an engine's impls under `#[cfg(feature = "<engine>")]`, so the names are fixed.
    plan.databases.iter().map(Engine::feature).collect()
}

/// The `[features]` body of a domain crate: `features`, with `engines` listed by `server` and
/// each declared after it.
fn domain_features_toml(features: &[DomainCargoFeature], engines: &[&str]) -> String {
    let mut out = String::new();
    if features.contains(&DomainCargoFeature::Server) {
        let entries = quoted_list(DomainCargoFeature::Server.entries().iter().chain(engines));
        out.push_str("# \"This build is a server\": it implies the engines its handlers call.\n");
        out.push_str(&format!("server = [{entries}]\n"));
        for engine in engines {
            out.push_str(&format!("{engine} = [\"fundamental/{engine}\"]\n"));
        }
    }
    let sync: Vec<&DomainCargoFeature> = features
        .iter()
        .filter(|feature| feature.is_slice_sync())
        .collect();
    if !sync.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(
            "# Slice sync: a browser or device build enables `device`, a slice server `sync-server`.\n",
        );
        for feature in sync {
            out.push_str(&feature.line());
            out.push('\n');
        }
    }
    if features.contains(&DomainCargoFeature::Events) {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(
            "# Messaging: a server build that publishes or subscribes to `events` enables it; a browser build never does.\n",
        );
        out.push_str(&DomainCargoFeature::Events.line());
        out.push('\n');
    }
    if features.contains(&DomainCargoFeature::Authz) {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(
            "# Authorization: an app that assembles the `authz` namespaces into its schema enables it.\n",
        );
        out.push_str(&DomainCargoFeature::Authz.line());
        out.push('\n');
    }
    out
}

/// The domain crate's `src/lib.rs`, declaring the module of each chosen content.
pub(super) fn domain_lib_rs(plan: &ProjectPlan) -> String {
    let mut out = format!(
        "//! Domain types and logic for the `{name}` project, compiled into every surface.\n",
        name = plan.name,
    );
    if !plan.contents.as_slice().is_empty() {
        out.push('\n');
    }
    for content in plan.contents.as_slice() {
        out.push_str(&content.root_lines());
    }
    out
}

/// Whether the slice store is YCQL-backed: `sync_store` if chosen, else YSQL when present.
pub(super) fn sync_uses_cql(plan: &ProjectPlan) -> bool {
    match &plan.sync_store {
        Some(Engine::CqlDb) => true,
        Some(_) => false,
        None => {
            let has_sql = plan
                .databases
                .iter()
                .any(|e| matches!(e, Engine::SqlDb | Engine::Other(_)));
            !has_sql && plan.databases.contains(&Engine::CqlDb)
        }
    }
}

/// The web app crate's `Cargo.toml`: an `rlib` beside the server binary, with `ssr` and `hydrate` modes.
#[expect(clippy::too_many_lines, reason = "readability baseline")]
pub(super) fn web_app_cargo_toml(plan: &ProjectPlan) -> String {
    let domain_sync_server = plan.domains.feature_entries("sync-server");
    let domain_server = plan.domains.feature_entries("server");
    let surface_features = web_surface_features(plan);
    // A native-only crate's ssr build serves the sibling `native/` crate, which needs only `web`.
    let mut ssr = vec!["\"fundamental/web\""];
    if plan.web {
        ssr.push("\"fundamental/app\"");
    }
    ssr.extend(surface_features.iter().map(String::as_str));
    if plan.sync {
        ssr.push(if sync_uses_cql(plan) {
            "\"fundamental/cql\""
        } else {
            "\"fundamental/sql\""
        });
        ssr.extend(domain_sync_server.iter().map(String::as_str));
    }
    ssr.extend(domain_server.iter().map(String::as_str));
    // A worker's handlers take the messages a domain's `events` module declares.
    let domain_events = plan.domains.feature_entries("events");
    if plan.worker {
        ssr.extend(domain_events.iter().map(String::as_str));
    }
    ssr.push("\"leptos/ssr\"");
    if plan.web {
        ssr.extend([
            "\"dep:tokio\"",
            "\"dep:tracing\"",
            "\"dep:tracing-subscriber\"",
        ]);
    }
    let ssr = ssr.join(", ");
    // A sync app's browser build is the device: offline mirror, sync engine and `use_live`.
    let hydrate = if plan.sync {
        format!(
            "[\"fundamental/web-hydrate\", \"fundamental/web-live\", \"fundamental/sync\", \"fundamental/ws_client\", {}, \"leptos/hydrate\"]",
            plan.domains.feature_entries("device").join(", ")
        )
    } else {
        "[\"fundamental/web-hydrate\", \"leptos/hydrate\"]".to_owned()
    };
    // A native-only app crate is a library hosted by the sibling `native/` crate.
    let bin_section = if plan.web {
        format!(
            "[[bin]]\n\
             name = \"{crate_name}\"\n\
             path = \"src/main.rs\"\n\
             required-features = [\"ssr\"]\n\n",
            crate_name = plan.app_crate_name
        )
    } else {
        String::new()
    };
    let domain = plan.domains.dependencies(2, &[]);
    let bin_deps = if plan.web {
        "tokio = { workspace = true, optional = true }\n\
         tracing = { workspace = true, optional = true }\n\
         tracing-subscriber = { workspace = true, optional = true }\n"
    } else {
        ""
    };
    // The hydrate build with actions sent over Tauri invoke instead of fetch.
    let tauri_feature = if plan.native {
        "tauri = [\"hydrate\", \"fundamental/web-hydrate-tauri\"]\n"
    } else {
        ""
    };
    format!(
        "[package]\n\
         name = \"{crate_name}\"\n\
         version = \"0.1.0\"\n\
         edition = \"2024\"\n\n\
         [lints]\n\
         workspace = true\n\n\
         {bin_section}\
         [dependencies]\n\
         fundamental = {{ workspace = true }}\n\
         {domain}\n\
         leptos = {{ version = \"0.8\", default-features = false, features = [\"islands\"] }}\n\
         serde = {{ workspace = true }}\n\
         wasm-bindgen = \"0.2\"\n\
         {bin_deps}\n\
         [build-dependencies]\n\
         fundamental_build = {{ git = \"{git}\" }}\n\n\
         [features]\n\
         default = [\"ssr\"]\n\
         ssr = [{ssr}]\n\
         hydrate = {hydrate}\n\
         # Enabled by `fun dev`, never by `fun build`.\n\
         introspect = [\"fundamental/introspect\"]\n\
         {tauri_feature}",
        crate_name = plan.app_crate_name,
        git = FUNDAMENTAL_GIT,
    )
}

/// The web app's `src/lib.rs`: the hydrate entry, the action mounts, and the server's `App`.
pub(super) fn web_lib_rs(plan: &ProjectPlan) -> String {
    let app = &plan.app_name;
    let server = if plan.web {
        let gate = ssr_gate();
        format!(
            "\n{}{}{}",
            surface_items(&plan.app_surfaces(), gate),
            app_fn(plan, gate),
            typedb_declaration(plan),
        )
    } else {
        String::new()
    };
    let slices = if plan.sync {
        "\n// Called by the hydrate entry before any island hydrates.\n\
         #[cfg(feature = \"hydrate\")]\n\
         mod live_boot;\n\
         #[cfg(feature = \"hydrate\")]\n\
         pub(crate) use live_boot::live_boot;\n"
    } else {
        ""
    };
    // The sample is the lines `fun generate action` prints, so it compiles when uncommented.
    let sample: String = MountedItem::sample_mount(&plan.domains)
        .iter()
        .map(|line| format!("//     {line}\n"))
        .collect();
    format!(
        "//! `{app}` app: browser (wasm) entry, built with `--features hydrate`.\n\n\
         #[cfg(feature = \"hydrate\")]\n\
         include!(concat!(env!(\"OUT_DIR\"), \"/hydrate.rs\"));\n\n\
         // List each action this app serves by its bare name, with its marker imported by\n\
         // name; an unlisted one has no stub to call:\n\
         {sample}\
         fundamental::mount_actions! {{}}\n\
         {slices}{server}",
    )
}

/// The web app's `build.rs`: one `PagesBuild` call over `pages/` (`Hydration::Live` on a sync app).
pub(super) fn web_build_rs(plan: &ProjectPlan) -> String {
    let boot = if plan.sync { "Live" } else { "Plain" };
    format!(
        "//! Generates the page routes, the hydrate entry and the address table from `pages/`.\n\n\
         fn main() -> std::process::ExitCode {{\n\
         \x20   fundamental_build::PagesBuild::run_build_script(fundamental_build::Hydration::{boot})\n\
         }}\n"
    )
}

/// The web app's `src/live_boot.rs`: the live-data bootstrap run before any island hydrates.
pub(super) fn web_live_boot_rs(plan: &ProjectPlan) -> String {
    let app = &plan.app_name;
    if plan.native {
        format!(
            "//! Boots the live-data context before any island hydrates.\n\n\
             /// Provides the app-wide live context: the host's database in the native webview.\n\
             pub(crate) fn live_boot() {{\n\
             \x20   #[cfg(feature = \"tauri\")]\n\
             \x20   {{\n\
             \x20       use fundamental::web::live::provide_live_hosted;\n\
             \x20       provide_live_hosted();\n\
             \x20   }}\n\
             \x20   // A browser deployment provides its own, with a session token:\n\
             \x20   #[cfg(not(feature = \"tauri\"))]\n\
             \x20   {{\n\
             \x20       // use fundamental::core::secrets::SecretString;\n\
             \x20       // use fundamental::offline::db::OfflineConfig;\n\
             \x20       // use fundamental::web::live::provide_live_lazy;\n\
             \x20       // use fundamental::ws_client::SyncClientConfig;\n\
             \x20       // let config = SyncClientConfig::new(\"wss://sync.example.com\", token);\n\
             \x20       // provide_live_lazy(config, OfflineConfig::persistent(\"{app}\"));\n\
             \x20   }}\n\
             }}\n"
        )
    } else {
        format!(
            "//! Boots the live-data context before any island hydrates.\n\n\
             /// Provides the app-wide live context; until it is wired, live views render empty.\n\
             pub(crate) fn live_boot() {{\n\
             \x20   // use fundamental::core::secrets::SecretString;\n\
             \x20   // use fundamental::offline::db::OfflineConfig;\n\
             \x20   // use fundamental::web::live::provide_live_lazy;\n\
             \x20   // use fundamental::ws_client::SyncClientConfig;\n\
             \x20   //\n\
             \x20   // let token = SecretString::new(/* your session token */.into());\n\
             \x20   // let config = SyncClientConfig::new(\"ws://localhost:{sync_port}\", token);\n\
             \x20   // provide_live_lazy(config, OfflineConfig::persistent(\"{app}\"));\n\
             }}\n",
            sync_port = plan.sync_port,
        )
    }
}

/// The sample home page (`pages/index.rs`), served at `/`.
pub(super) fn web_page_index_rs(islands_crate: bool) -> String {
    // With an islands crate, the island lives where the browser bundle links it (a crate the
    // islands crate uses), so the sample is `pub` for the page to import it from there.
    let sample = if islands_crate {
        format!(
            "// Write an `#[island]` in a crate the app's islands crate uses, the domain crate by default:\n\
             // the page renders it from that crate. It is written there, never in `pages/`. That crate\n\
             // needs a direct `leptos` dependency with the `islands` feature, an `ssr` feature and\n\
             // a `hydrate` feature. Put this sample in that crate:\n\
             //\n\
             {counter}\
             //\n\
             // Then in `page`, with `Counter` imported from that crate: view! {{ <main><Counter/></main> }}\n",
            counter = sample_counter_island("pub ")
        )
    } else {
        format!(
            "// Write an `#[island]` component and render it from `page`, never on `page` itself.\n\
             //\n\
             {counter}\
             //\n\
             // Then in `page`: view! {{ <main><Counter/></main> }}\n",
            counter = sample_counter_island("")
        )
    };
    format!(
        "//! The home page, served at `/`.\n\n\
         use fundamental::web::prelude::*;\n\n\
         /// The page rendered at `/`. Add more files under `pages/` for more routes.\n\
         pub fn page() -> impl IntoView {{\n\
         \x20   view! {{ <main><h1>\"Welcome to Fundamental\"</h1></main> }}\n\
         }}\n\n\
         {sample}"
    )
}

/// The sample page's commented-out `Counter` island, declared with the visibility `vis`.
fn sample_counter_island(vis: &str) -> String {
    format!(
        "// #[island]\n\
         // {vis}fn Counter() -> impl IntoView {{\n\
         //     let (count, set) = signal(0);\n\
         //     view! {{\n\
         //         <button on:click=move |_| set.update(|n| *n += 1)>\n\
         //             \"clicks: \" {{move || count.get()}}\n\
         //         </button>\n\
         //     }}\n\
         // }}\n"
    )
}

/// The Tailwind (v4) entry stylesheet, scanning `pages/` for class names.
pub(super) fn tailwind_input_css() -> String {
    "@import \"tailwindcss\";\n@source \"../pages\";\n".to_string()
}

/// `pages/document.rs`, the document shell; `None` when the site's `App::document` is the shell.
pub(super) fn web_document_rs(plan: &ProjectPlan) -> Option<String> {
    if plan.web {
        return None;
    }
    let (link, hint) = if plan.tailwind {
        (
            "<link rel=\\\"stylesheet\\\" href=\\\"/_fundamental/app.css\\\">",
            String::new(),
        )
    } else {
        (
            "",
            "         \x20   // A stylesheet built into dist/app.css (by a `css_command`) is linked with:\n\
             \x20   //   <link rel=\"stylesheet\" href=\"/_fundamental/app.css\">\n"
                .to_string(),
        )
    };
    Some(format!(
        "//! The HTML document shell wrapping every rendered page.\n\n\
         use fundamental::web::PageContext;\n\n\
         /// Wraps the rendered `body` in the HTML document that loads the wasm bundle.\n\
         pub fn document(ctx: &PageContext, body: &str) -> String {{\n\
         \x20   let boot = ctx.hydration_script(\"/_fundamental/{crate_name}.js\");\n\
         {hint}\
         \x20   // `en` until the surface configures a `LocalePolicy`.\n\
         \x20   let lang = ctx.locale().map_or(\"en\", |locale| locale.language());\n\
         \x20   let head = \"<meta charset=\\\"utf-8\\\"><meta name=\\\"viewport\\\" content=\\\"width=device-width, initial-scale=1\\\">{link}<title>{app}</title>\";\n\
         \x20   format!(\"<!DOCTYPE html><html lang=\\\"{{lang}}\\\"><head>{{head}}{{boot}}</head><body>{{body}}</body></html>\")\n\
         }}\n",
        crate_name = plan.app_crate_name,
        app = plan.app_name,
    ))
}

#[cfg(test)]
mod tests {
    use super::super::app_templates::{app_cargo_toml, app_lib_rs, app_main_rs};
    use super::*;
    use crate::Surface;
    use crate::commands::new::islands_lib_rs;
    use crate::helpers::{AppDomains, CrateManifest, DomainCrate, DomainName};
    use std::path::{Path, PathBuf};
    use syn::parse_file;
    use toml::Table;

    fn plan(surfaces: &[Surface]) -> ProjectPlan {
        let domain = DomainName::parse("demo").expect("a valid domain name");
        plan_beside(surfaces, DomainCrate::scaffolded(&domain))
    }

    fn plan_beside(surfaces: &[Surface], domain: DomainCrate) -> ProjectPlan {
        plan_with(surfaces, AppDomains::one(domain))
    }

    fn plan_with(surfaces: &[Surface], domains: AppDomains) -> ProjectPlan {
        ProjectPlan::new("demo", PathBuf::from("demo"), surfaces, domains)
    }

    /// An app that depends on the domains `shared` and `billing`.
    fn beside_two_domains(surfaces: &[Surface]) -> ProjectPlan {
        plan_with(surfaces, AppDomains::scaffolded_as(&["shared", "billing"]))
    }

    fn combinations(web: bool) -> Vec<Vec<Surface>> {
        let mut all = Vec::new();
        for mask in 1_u8..16 {
            let mut surfaces: Vec<Surface> = [
                Surface::Worker,
                Surface::Socket,
                Surface::Api,
                Surface::Sync,
            ]
            .into_iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .map(|(_, surface)| surface)
            .collect();
            if web {
                surfaces.push(Surface::Web);
            }
            all.push(surfaces);
        }
        if web {
            all.push(vec![Surface::Web]);
        }
        all
    }

    fn parses(name: &str, src: &str) {
        if let Err(e) = parse_file(src) {
            panic!("generated {name} is invalid: {e}\n{src}");
        }
    }

    #[test]
    fn each_surface_combination_parses() {
        for surfaces in combinations(false) {
            let plan = plan(&surfaces);
            parses(&format!("lib.rs for {surfaces:?}"), &app_lib_rs(&plan));
            parses(&format!("main.rs for {surfaces:?}"), &app_main_rs(&plan));
        }
        for surfaces in combinations(true) {
            parses(
                &format!("web lib.rs for {surfaces:?}"),
                &web_lib_rs(&plan(&surfaces)),
            );
        }
    }

    #[test]
    fn every_main_runs_the_app_in_one_line() {
        let one_line = "fn main() -> std::process::ExitCode {\n    main::app().run()\n}\n";
        for surfaces in combinations(false).into_iter().chain(combinations(true)) {
            let main = app_main_rs(&plan(&surfaces));
            assert!(main.ends_with(one_line), "{surfaces:?}: {main}");
            assert!(!main.contains("Runtime"), "{main}");
            assert!(!main.contains("tokio::main"), "{main}");
        }
    }

    #[test]
    fn the_app_declares_one_line_per_surface() {
        let lib = app_lib_rs(&plan(&[
            Surface::Worker,
            Surface::Socket,
            Surface::Api,
            Surface::Sync,
        ]));
        assert!(
            lib.contains("pub fn app() -> fundamental::App<()> {"),
            "{lib}"
        );
        assert!(lib.contains("    fundamental::app!()\n"), "{lib}");
        for line in [
            ".api(register_api)",
            ".actions(describe_actions)",
            ".worker(register_workers)",
            ".messages(describe_messages)",
            ".socket(|router| router.route(on_ping_route()))",
            ".socket_config(fundamental::ws::WsConfig::public)",
            ".sync(register_slices)",
            ".projections(register_projections)",
            ".state(|_| Ok(()))",
        ] {
            assert!(lib.contains(line), "{line}: {lib}");
        }
        assert!(
            lib.contains("fundamental::mount_workers! { on_hello }"),
            "{lib}"
        );
        assert!(lib.contains("fundamental::mount_slices! {}"), "{lib}");
        assert!(!lib.contains("Runtime"), "{lib}");
        assert!(!lib.contains("surface_enabled"), "{lib}");

        let worker = app_lib_rs(&plan(&[Surface::Worker]));
        assert!(worker.contains(".worker(register_workers)"), "{worker}");
        assert!(
            !worker.contains(".state("),
            "a worker serves no state: {worker}"
        );
        assert!(!worker.contains(".api("), "{worker}");
    }

    #[test]
    fn an_api_app_mounts_its_actions_and_declares_the_dev_tools() {
        let api = plan(&[Surface::Api]);
        let lib = app_lib_rs(&api);
        assert!(lib.contains("fundamental::mount_actions! {}"), "{lib}");
        assert!(lib.contains("Ok(register_actions(router)?.route("), "{lib}");
        let toml = app_cargo_toml(&api);
        assert!(toml.contains("features = [\"app\", \"api\"]"), "{toml}");
        assert!(
            toml.contains("introspect = [\"fundamental/introspect\"]"),
            "{toml}"
        );
        let manifest = app_manifest(&api).unwrap_or_default();
        assert!(manifest.contains("api = { port = 16001 }"), "{manifest}");
    }

    #[test]
    fn a_sync_app_asks_for_the_sync_server_and_its_store() {
        use crate::engine::Engine;

        let sql = plan(&[Surface::Sync]).with_databases(vec![Engine::SqlDb]);
        let toml = app_cargo_toml(&sql);
        assert!(toml.contains("\"sync_server\""), "{toml}");
        assert!(toml.contains("\"sql\""), "{toml}");
        let manifest = app_manifest(&sql).unwrap_or_default();
        assert!(manifest.contains("sync = { port = 9100 }"), "{manifest}");

        let cql = plan(&[Surface::Sync]).with_databases(vec![Engine::CqlDb]);
        assert!(app_cargo_toml(&cql).contains("\"cql\""));
        assert!(app_lib_rs(&cql).contains("default CQL keyspace"));
        assert!(!app_lib_rs(&cql).contains(".sync_store("));
    }

    #[test]
    fn a_sync_app_told_cql_beside_sql_names_its_store() {
        use crate::engine::Engine;

        let both = plan(&[Surface::Sync]).with_databases(vec![Engine::SqlDb, Engine::CqlDb]);
        assert!(!app_lib_rs(&both).contains(".sync_store("));
        let over_cql = both.with_sync_store(Some(Engine::CqlDb));
        let lib = app_lib_rs(&over_cql);
        assert!(
            lib.contains("        .sync_store(fundamental::app::SyncStore::Cql)\n"),
            "{lib}"
        );
    }

    #[test]
    fn subscribe_is_aliased_only_when_both_surfaces_are_present() {
        let both = app_lib_rs(&plan(&[Surface::Worker, Surface::Socket]));
        assert!(both.contains("subscribe as nats_subscribe"), "{both}");
        assert!(both.contains("subscribe as ws_subscribe"), "{both}");
        assert!(both.contains("#[nats_subscribe]"), "{both}");
        assert!(
            both.contains("#[ws_subscribe(socket = \"ping\")]"),
            "{both}"
        );

        let worker = app_lib_rs(&plan(&[Surface::Worker]));
        assert!(!worker.contains(" as nats_subscribe"), "{worker}");
        assert!(worker.contains("#[subscribe]"), "{worker}");
    }

    #[test]
    fn a_web_app_declares_every_surface_in_its_library() {
        let web = plan(&[Surface::Web, Surface::Worker, Surface::Api]);
        let lib = web_lib_rs(&web);
        assert!(
            lib.contains("#[cfg(feature = \"ssr\")]\npub fn app() -> fundamental::App<()> {"),
            "{lib}"
        );
        assert!(
            lib.contains(".pages(|router| register_actions(register_pages(router)?))"),
            "{lib}"
        );
        assert!(lib.contains(".worker(register_workers)"), "{lib}");
        assert!(lib.contains(".api(register_api)"), "{lib}");
        assert!(lib.contains("Ok(router.route(Route::post("), "{lib}");
        assert!(
            lib.contains("#[cfg(feature = \"ssr\")]\nfundamental::mount_workers! { on_hello }"),
            "{lib}"
        );
        // Declared once; the commented sample above it declares nothing.
        assert_eq!(
            lib.lines()
                .filter(|line| line.starts_with("fundamental::mount_actions!"))
                .count(),
            1,
            "{lib}"
        );
        assert!(web_document_rs(&web).is_none());
    }

    #[test]
    fn a_web_apps_server_build_carries_every_surface() {
        let web = plan(&[Surface::Web, Surface::Worker, Surface::Api]);
        let toml = web_app_cargo_toml(&web);
        assert!(toml.contains("\"fundamental/app\""), "{toml}");
        assert!(toml.contains("\"fundamental/nats\""), "{toml}");
        assert!(toml.contains("\"fundamental/api\""), "{toml}");
        assert!(!toml.contains("\"fundamental/runtime\""), "{toml}");
        assert!(toml.contains("required-features = [\"ssr\"]"), "{toml}");
        let hydrate = toml
            .lines()
            .find(|l| l.trim_start().starts_with("hydrate ="))
            .expect("hydrate feature line");
        assert!(
            !hydrate.contains("nats") && !hydrate.contains("/api"),
            "{hydrate}"
        );

        let manifest = app_manifest(&web).unwrap_or_default();
        assert!(manifest.contains("worker = {}"), "{manifest}");
        assert!(manifest.contains("web = { port = 11001 }"), "{manifest}");
    }

    #[test]
    fn a_native_only_crate_keeps_its_document_and_declares_no_app() {
        let native = plan(&[Surface::Native]);
        assert!(web_document_rs(&native).is_some());
        assert!(!web_lib_rs(&native).contains("pub fn app()"));
    }

    #[test]
    fn the_sample_page_sends_an_island_to_a_crate_the_islands_crate_uses() {
        let page = web_page_index_rs(true);
        assert!(!page.contains("apps/<app>/islands"), "{page}");
        assert!(
            page.contains("a crate the app's islands crate uses, the domain crate by default"),
            "{page}"
        );
        assert!(page.contains("renders it from that crate"), "{page}");
        assert!(page.contains("never in `pages/`"), "{page}");
    }

    #[test]
    fn the_islands_crate_header_sends_an_island_where_the_sample_page_does() {
        let header = islands_lib_rs("my-site", "my_site", &AppDomains::single());
        assert!(
            header.contains("an `#[island]` lives in a crate this one uses"),
            "{header}"
        );
    }

    #[test]
    fn the_sample_page_names_what_the_islands_home_crate_needs() {
        let page = web_page_index_rs(true);
        assert!(
            page.contains("a direct `leptos` dependency with the `islands` feature"),
            "{page}"
        );
        assert!(page.contains("an `ssr` feature"), "{page}");
        assert!(page.contains("a `hydrate` feature"), "{page}");
        assert!(page.contains("// #[island]\n// pub fn Counter()"), "{page}");
    }

    #[test]
    fn the_sample_page_of_a_web_app_without_an_islands_crate_is_unchanged() {
        let expected = "//! The home page, served at `/`.\n\n\
             use fundamental::web::prelude::*;\n\n\
             /// The page rendered at `/`. Add more files under `pages/` for more routes.\n\
             pub fn page() -> impl IntoView {\n\
             \x20   view! { <main><h1>\"Welcome to Fundamental\"</h1></main> }\n\
             }\n\n\
             // Write an `#[island]` component and render it from `page`, never on `page` itself.\n\
             //\n\
             // #[island]\n\
             // fn Counter() -> impl IntoView {\n\
             //     let (count, set) = signal(0);\n\
             //     view! {\n\
             //         <button on:click=move |_| set.update(|n| *n += 1)>\n\
             //             \"clicks: \" {move || count.get()}\n\
             //         </button>\n\
             //     }\n\
             // }\n\
             //\n\
             // Then in `page`: view! { <main><Counter/></main> }\n";
        assert_eq!(web_page_index_rs(false), expected);
    }

    #[test]
    fn web_app_sources_parse() {
        let plan = plan(&[Surface::Web]);
        for (name, src) in [
            ("main.rs", app_main_rs(&plan)),
            ("lib.rs", web_lib_rs(&plan)),
            ("build.rs", web_build_rs(&plan)),
            ("pages/index.rs", web_page_index_rs(true)),
            ("pages/index.rs", web_page_index_rs(false)),
        ] {
            parse_file(&src)
                .unwrap_or_else(|e| panic!("generated web {name} is invalid: {e}\n{src}"));
        }
    }

    #[test]
    fn sync_app_wires_the_live_bootstrap() {
        let websync = plan(&[Surface::Web, Surface::Sync]);
        let build = web_build_rs(&websync);
        assert!(
            build.contains("PagesBuild::run_build_script(fundamental_build::Hydration::Live)"),
            "{build}"
        );
        let lib = web_lib_rs(&websync);
        assert!(lib.contains("mod live_boot;"), "{lib}");
        assert!(
            lib.contains("pub(crate) use live_boot::live_boot;"),
            "{lib}"
        );
        assert!(lib.contains(".sync(register_slices)"), "{lib}");
        let toml = web_app_cargo_toml(&websync);
        assert!(toml.contains("\"fundamental/web-live\""), "{toml}");
        assert!(toml.contains("\"fundamental/sync_server\""), "{toml}");

        let web = plan(&[Surface::Web]);
        assert!(
            web_build_rs(&web)
                .contains("PagesBuild::run_build_script(fundamental_build::Hydration::Plain)"),
            "{}",
            web_build_rs(&web)
        );
        assert!(!web_lib_rs(&web).contains("live_boot"));
        assert!(!web_app_cargo_toml(&web).contains("web-live"));
    }

    #[test]
    fn an_app_beside_two_domains_depends_on_each_with_the_features_it_needs() {
        let toml = app_cargo_toml(&beside_two_domains(&[Surface::Api, Surface::Sync]));
        let manifest: Table = toml.parse().expect("a manifest");
        for package in ["domain_shared", "domain_billing"] {
            let features = manifest["dependencies"][package]["features"]
                .as_array()
                .unwrap_or_else(|| panic!("{package} asks for features: {toml}"));
            let features: Vec<_> = features.iter().filter_map(|f| f.as_str()).collect();
            assert_eq!(features, ["server", "sync-server"], "{package}");
        }
    }

    #[test]
    fn a_web_app_beside_two_domains_asks_each_for_its_server_and_device_builds() {
        let toml = web_app_cargo_toml(&beside_two_domains(&[Surface::Web, Surface::Sync]));
        let manifest: Table = toml.parse().expect("a manifest");
        let listed = |feature: &str| -> Vec<String> {
            manifest["features"][feature]
                .as_array()
                .expect("a feature list")
                .iter()
                .filter_map(|entry| entry.as_str())
                .filter(|entry| entry.starts_with("domain_"))
                .map(str::to_owned)
                .collect()
        };
        assert_eq!(
            listed("ssr"),
            [
                "domain_shared/sync-server",
                "domain_billing/sync-server",
                "domain_shared/server",
                "domain_billing/server"
            ]
        );
        assert_eq!(
            listed("hydrate"),
            ["domain_shared/device", "domain_billing/device"]
        );
    }

    #[test]
    fn a_web_app_beside_two_domains_depends_on_each_without_features() {
        let toml = web_app_cargo_toml(&beside_two_domains(&[Surface::Web]));
        assert!(
            toml.contains(
                "domain_shared = { workspace = true }\ndomain_billing = { workspace = true }\n"
            ),
            "{toml}"
        );
    }

    #[test]
    fn the_comments_of_a_web_app_beside_two_domains_name_each() {
        let lib = web_lib_rs(&beside_two_domains(&[Surface::Web, Surface::Sync]));
        parse_file(&lib).unwrap_or_else(|e| panic!("invalid lib.rs: {e}\n{lib}"));
        assert!(
            lib.contains(
                "//     use domain_shared::CreateSharedThing;\n\
                 //     use domain_billing::CreateBillingThing;\n\
                 //     fundamental::mount_actions! { CreateSharedThing, CreateBillingThing }\n\
                 fundamental::mount_actions! {}\n"
            ),
            "{lib}"
        );
        assert!(
            lib.contains(
                "// List each `domain_shared::slices::<Slice>` or `domain_billing::slices::<Slice>` this surface serves."
            ),
            "{lib}"
        );
    }

    /// A web and sync app beside the single crate at `domain/`.
    fn beside_the_single_domain() -> ProjectPlan {
        plan_beside(&[Surface::Web, Surface::Sync], DomainCrate::single())
    }

    #[test]
    fn an_app_beside_the_single_domain_crate_depends_on_it_by_path_as_domain() {
        let toml = web_app_cargo_toml(&beside_the_single_domain());
        assert!(
            toml.contains("domain = { path = \"../../domain\" }"),
            "{toml}"
        );
    }

    #[test]
    fn an_app_beside_the_single_domain_crate_asks_domain_for_its_features() {
        let toml = web_app_cargo_toml(&beside_the_single_domain());
        assert!(toml.contains("\"domain/sync-server\""), "{toml}");
        assert!(toml.contains("\"domain/server\""), "{toml}");
        assert!(toml.contains("\"domain/device\""), "{toml}");
    }

    #[test]
    fn the_actions_comment_beside_the_single_domain_crate_names_it_domain() {
        let lib = web_lib_rs(&beside_the_single_domain());
        assert!(
            lib.contains(
                "//     use domain::CreateThing;\n\
                 //     fundamental::mount_actions! { CreateThing }\n\
                 fundamental::mount_actions! {}\n"
            ),
            "{lib}"
        );
    }

    #[test]
    fn the_slices_comment_beside_the_single_domain_crate_names_it_domain() {
        let lib = web_lib_rs(&beside_the_single_domain());
        assert!(lib.contains("`domain::slices::<Slice>`"), "{lib}");
    }

    #[test]
    fn a_web_library_with_its_sample_mount_parses() {
        let lib = web_lib_rs(&plan(&[Surface::Web, Surface::Sync]));
        parse_file(&lib).unwrap_or_else(|e| panic!("invalid lib.rs: {e}\n{lib}"));
    }

    #[test]
    fn the_actions_comment_in_a_web_library_names_the_domain_by_its_package() {
        let lib = web_lib_rs(&plan(&[Surface::Web, Surface::Sync]));
        assert!(
            lib.contains(
                "// List each action this app serves by its bare name, with its marker imported by\n\
                 // name; an unlisted one has no stub to call:\n\
                 //     use domain_demo::CreateThing;\n\
                 //     fundamental::mount_actions! { CreateThing }\n\
                 fundamental::mount_actions! {}\n"
            ),
            "{lib}"
        );
    }

    #[test]
    fn the_actions_comment_in_a_web_library_names_no_action_by_a_crate_path() {
        let lib = web_lib_rs(&plan(&[Surface::Web, Surface::Sync]));
        assert!(!lib.contains("domain_demo::<Action>"), "{lib}");
    }

    #[test]
    fn the_slices_comment_in_a_web_library_names_the_domain_by_its_package() {
        let lib = web_lib_rs(&plan(&[Surface::Web, Surface::Sync]));
        assert!(lib.contains("`domain_demo::slices::<Slice>`"), "{lib}");
    }

    #[test]
    fn the_projections_comment_in_a_web_library_names_the_domain_by_its_package() {
        let lib = web_lib_rs(&plan(&[Surface::Web, Surface::Sync]));
        assert!(
            lib.contains("`domain_demo::projections::<Projection>`"),
            "{lib}"
        );
    }

    #[test]
    fn comments_in_an_api_library_name_the_domain_by_its_package() {
        let api = app_lib_rs(&plan(&[Surface::Api]));
        assert!(
            api.contains("// List each `domain_demo::<Action>`"),
            "{api}"
        );
    }

    #[test]
    fn a_web_apps_features_name_the_domain_by_its_package() {
        let toml = web_app_cargo_toml(&plan(&[Surface::Web, Surface::Sync]));
        assert!(toml.contains("\"domain_demo/sync-server\""), "{toml}");
        assert!(toml.contains("\"domain_demo/device\""), "{toml}");
    }

    #[test]
    fn a_web_apps_features_never_name_the_fixed_domain_alias() {
        let toml = web_app_cargo_toml(&plan(&[Surface::Web, Surface::Sync]));
        assert!(!toml.contains("\"domain/"), "{toml}");
    }

    #[test]
    fn live_boot_variants_parse_and_match_their_surfaces() {
        let native_sync = plan(&[Surface::Web, Surface::Native, Surface::Sync]);
        let src = web_live_boot_rs(&native_sync);
        parse_file(&src).unwrap_or_else(|e| panic!("{e}:\n{src}"));
        assert!(src.contains("provide_live_hosted();"), "{src}");
        assert!(src.contains("#[cfg(feature = \"tauri\")]"), "{src}");

        let web_sync = plan(&[Surface::Web, Surface::Sync]);
        let src = web_live_boot_rs(&web_sync);
        parse_file(&src).unwrap_or_else(|e| panic!("{e}:\n{src}"));
        assert!(!src.contains("host_sync_config"), "{src}");
        assert!(src.contains("your session token"), "{src}");
        assert!(src.contains("ws://localhost:9100"), "{src}");
    }

    #[test]
    fn web_app_cargo_and_manifest_are_wired() {
        let plan = plan(&[Surface::Web]);
        let toml = web_app_cargo_toml(&plan);
        assert!(!toml.contains("cdylib"), "{toml}");
        assert!(
            toml.contains("ssr = [\"fundamental/web\", \"fundamental/app\""),
            "{toml}"
        );
        assert!(
            toml.contains("hydrate = [\"fundamental/web-hydrate\""),
            "{toml}"
        );
        assert!(toml.contains("fundamental_build = { git ="), "{toml}");

        let manifest = app_manifest(&plan).unwrap_or_default();
        assert!(manifest.contains("web = { port = 11001 }"), "{manifest}");
    }

    #[test]
    fn tailwind_wires_the_css_command_link_and_input() {
        let plan = plan(&[Surface::Web, Surface::Worker]).with_tailwind(true);

        let manifest = app_manifest(&plan).unwrap_or_default();
        assert!(
            manifest.contains("css_command = \"tailwindcss -i styles/input.css -o dist/app.css\""),
            "{manifest}"
        );
        let lib = web_lib_rs(&plan);
        assert!(lib.contains(".head(style_links)"), "{lib}");
        assert!(lib.contains("/_fundamental/app.css"), "{lib}");

        let input = tailwind_input_css();
        assert!(input.contains("@import \"tailwindcss\""), "{input}");
        assert!(input.contains("@source \"../pages\""), "{input}");

        let plain_plan = plan.with_tailwind(false);
        assert!(
            !app_manifest(&plain_plan)
                .unwrap_or_default()
                .contains("css_command")
        );
        assert!(!web_lib_rs(&plain_plan).contains("style_links"));
    }

    #[test]
    fn no_workspace_patches_a_crate_whatever_its_surfaces_and_databases() {
        use crate::engine::Engine;

        for plan in [
            plan(&[]),
            plan(&[Surface::Web]),
            plan(&[Surface::Web]).with_databases(vec![Engine::SqlDb]),
            plan(&[Surface::Api]).with_databases(vec![Engine::CqlDb]),
            plan(&[Surface::Worker, Surface::Sync, Surface::Native]),
        ] {
            let workspace = workspace_cargo_toml(&plan);
            assert!(!workspace.contains("[patch"), "{workspace}");
            assert!(!workspace.contains("sqlx-sqlite"), "{workspace}");
        }
    }

    #[test]
    fn app_cargo_enables_the_app() {
        let toml = app_cargo_toml(&plan(&[Surface::Worker]));
        assert!(toml.contains("features = [\"app\", \"nats\"]"), "{toml}");
    }

    #[test]
    fn the_test_profile_optimises_dependencies() {
        for layout in [vec![Surface::Worker], vec![]] {
            let workspace = workspace_cargo_toml(&plan(&layout));
            let parsed: Table = workspace.parse().expect("valid TOML");
            assert!(parsed["profile"].get("test").is_none(), "{workspace}");
            assert_eq!(
                parsed["profile"]["dev"]["package"]["*"]["opt-level"].as_integer(),
                Some(2),
                "{workspace}"
            );
        }
    }

    #[test]
    fn the_nextest_configuration_runs_tests_in_parallel() {
        let parsed: Table = nextest_toml().parse().expect("valid TOML");
        assert_eq!(
            parsed["profile"]["default"]["test-threads"].as_str(),
            Some("num-cpus")
        );
        assert!(parsed["profile"]["default"].get("overrides").is_none());
        assert_eq!(
            parsed["profile"]["agent"]["fail-fast"].as_bool(),
            Some(false)
        );
        assert_eq!(
            parsed["profile"]["agent"]["junit"]["path"].as_str(),
            Some("junit.xml")
        );
    }

    #[test]
    fn the_slow_tests_wait_for_a_release() {
        let parsed: Table = nextest_toml().parse().expect("valid TOML");
        let fast = "not (test(/^stack::/) or test(/^browser::/))";
        assert_eq!(
            parsed["profile"]["default"]["default-filter"].as_str(),
            Some(fast)
        );
        assert_eq!(
            parsed["profile"]["agent"]["default-filter"].as_str(),
            Some(fast)
        );
        assert_eq!(
            parsed["profile"]["release"]["default-filter"].as_str(),
            Some("all()")
        );
    }

    #[test]
    fn fundamental_is_a_workspace_git_dependency() {
        for layout in [vec![Surface::Worker], vec![]] {
            let workspace = workspace_cargo_toml(&plan(&layout));
            assert!(
                workspace.contains(&format!("fundamental = {{ git = \"{FUNDAMENTAL_GIT}\" }}")),
                "{workspace}"
            );
            assert!(
                workspace.contains("[workspace.dependencies]"),
                "{workspace}"
            );
        }

        let app = app_cargo_toml(&plan(&[Surface::Worker]));
        let domain = domain_cargo_toml(&plan(&[]).with_contents(vec![DomainContent::Models]));
        assert!(
            app.contains("fundamental = { workspace = true, features = ["),
            "{app}"
        );
        assert!(app.contains("serde = { workspace = true }"), "{app}");
        assert!(
            domain.contains("fundamental = { workspace = true }"),
            "{domain}"
        );
        for toml in [&app, &domain] {
            assert!(!toml.contains("git ="), "{toml}");
        }
    }

    #[test]
    fn workspace_members_pair_the_domain_with_each_app() {
        let app = workspace_cargo_toml(&plan(&[Surface::Worker]));
        assert!(
            app.contains("members = [\"domain/demo\", \"apps/main\"]"),
            "{app}"
        );

        let library = workspace_cargo_toml(&plan(&[]));
        assert!(library.contains("members = [\"domain/demo\"]"), "{library}");
    }

    #[test]
    fn the_workspace_declares_the_domain_as_a_dependency_by_its_path() {
        let workspace = workspace_cargo_toml(&plan(&[Surface::Worker]));
        let parsed: Table = workspace.parse().expect("valid TOML");
        assert_eq!(
            parsed["workspace"]["dependencies"]["domain_demo"]["path"].as_str(),
            Some("domain/demo"),
            "{workspace}"
        );
    }

    #[test]
    fn app_asks_the_shared_domain_crate_for_its_server_capability() {
        let toml = app_cargo_toml(&plan(&[Surface::Api]));
        assert!(
            toml.contains("domain_demo = { workspace = true, features = [\"server\"] }"),
            "{toml}"
        );

        let domain = domain_cargo_toml(&plan(&[Surface::Worker]));
        assert!(domain.contains("name = \"domain_demo\""), "{domain}");
        assert!(
            domain.contains("server = [\"fundamental/server\"]"),
            "{domain}"
        );
    }

    #[test]
    fn a_bare_domain_on_another_takes_it_through_the_workspace() {
        let shared = DomainCrate::scaffolded_as("shared");
        let domain = domain_cargo_toml(&plan(&[]).with_bases(vec![shared]));
        assert_eq!(
            domain,
            "[package]\n\
             name = \"domain_demo\"\n\
             version = \"0.1.0\"\n\
             edition = \"2024\"\n\n\
             [lints]\n\
             workspace = true\n\n\
             [dependencies]\n\
             domain_shared = { workspace = true }\n"
        );
    }

    #[test]
    fn a_domain_lists_the_domains_it_is_on_after_its_own_dependencies() {
        let bases = vec![
            DomainCrate::scaffolded_as("shared"),
            DomainCrate::scaffolded_as("ledger"),
        ];
        let domain = domain_cargo_toml(
            &plan(&[])
                .with_contents(vec![DomainContent::Models])
                .with_bases(bases),
        );
        let dependencies = domain
            .split("[dependencies]\n")
            .nth(1)
            .and_then(|rest| rest.split("\n\n").next())
            .expect("a [dependencies] table");
        let last: Vec<&str> = dependencies.lines().rev().take(2).collect();
        assert_eq!(
            last,
            [
                "domain_ledger = { workspace = true }",
                "domain_shared = { workspace = true }"
            ],
            "{domain}"
        );
    }

    #[test]
    fn a_domain_on_another_keeps_its_own_dependencies() {
        let domain = domain_cargo_toml(
            &plan(&[])
                .with_contents(vec![DomainContent::Models])
                .with_bases(vec![DomainCrate::scaffolded_as("shared")]),
        );
        let parsed: Table = domain.parse().expect("valid TOML");
        assert_eq!(
            parsed["dependencies"]["fundamental"]["workspace"].as_bool(),
            Some(true),
            "{domain}"
        );
    }

    #[test]
    fn a_domain_on_another_is_written_as_the_manifest_editor_would_add_it() {
        let path = Path::new("domain/demo/Cargo.toml");
        for surfaces in [&[][..], &[Surface::Api][..]] {
            for content in DomainContent::ALL {
                let alone = plan(surfaces).with_contents(vec![content]);
                let mut edited =
                    CrateManifest::parse(path, &domain_cargo_toml(&alone)).expect("valid TOML");
                edited
                    .ensure_workspace_dependency("domain_shared")
                    .expect("a dependencies table");
                let on = plan(surfaces)
                    .with_contents(vec![content])
                    .with_bases(vec![DomainCrate::scaffolded_as("shared")]);
                assert_eq!(
                    domain_cargo_toml(&on),
                    edited.text(),
                    "{} with {surfaces:?}",
                    content.name()
                );
            }
        }
    }

    #[test]
    fn a_feature_another_app_asks_is_written_as_the_plan_app_would_ask_it() {
        let contents = vec![DomainContent::Models, DomainContent::Actions];
        let asked = domain_cargo_toml(
            &plan(&[])
                .with_contents(contents.clone())
                .with_asked_features(vec![DomainCargoFeature::Server]),
        );
        let own = domain_cargo_toml(&plan(&[Surface::Api]).with_contents(contents));
        assert_eq!(asked, own);
    }

    #[test]
    fn a_chosen_engine_becomes_a_capability_feature_that_server_implies() {
        let domain = domain_cargo_toml(
            &plan(&[Surface::Api])
                .with_contents(vec![DomainContent::Models])
                .with_databases(vec![crate::engine::Engine::SqlDb]),
        );
        assert!(domain.contains("sql = [\"fundamental/sql\"]"), "{domain}");
        let server = domain
            .lines()
            .find(|l| l.starts_with("server = "))
            .expect("a server feature line");
        assert!(server.contains("\"fundamental/server\""), "{server}");
        assert!(server.contains("\"sql\""), "{server}");
    }

    #[test]
    fn only_the_chosen_engine_gets_a_capability_feature() {
        let domain = domain_cargo_toml(
            &plan(&[Surface::Api])
                .with_contents(vec![DomainContent::Models])
                .with_databases(vec![crate::engine::Engine::CqlDb]),
        );
        assert!(domain.contains("cql = [\"fundamental/cql\"]"), "{domain}");
        assert!(!domain.contains("sql"), "{domain}");
    }

    #[test]
    fn a_database_less_project_links_no_driver_on_any_surface() {
        let domain = domain_cargo_toml(&plan(&[Surface::Native]));
        assert!(
            domain.contains("server = [\"fundamental/server\"]"),
            "{domain}"
        );
        assert!(!domain.contains("sql"), "{domain}");
        assert!(!domain.contains("cql"), "{domain}");
    }

    #[test]
    fn the_domain_lib_gates_neither_the_models_nor_the_action_types() {
        let lib = domain_lib_rs(&plan(&[Surface::Api]).with_contents(DomainContent::ALL.to_vec()));
        assert!(lib.contains("pub mod models;"), "{lib}");
        assert!(lib.contains("pub mod actions;"), "{lib}");
        assert!(!lib.contains("target_arch"), "{lib}");
        // The only gates are those of the slices, projections, events and authz modules.
        assert_eq!(lib.matches("#[cfg(feature").count(), 4, "{lib}");
        assert!(
            lib.contains("#[cfg(feature = \"authz\")]\npub mod authz;"),
            "{lib}"
        );
        assert!(
            lib.contains("#[cfg(feature = \"sync\")]\npub mod slices;"),
            "{lib}"
        );
        assert!(
            lib.contains("#[cfg(feature = \"sync-server\")]\npub mod projections;"),
            "{lib}"
        );
        assert!(
            lib.contains("#[cfg(feature = \"events\")]\npub mod events;"),
            "{lib}"
        );
    }

    #[test]
    fn only_the_web_apps_ssr_build_asks_for_the_domain_server_capability() {
        let toml = web_app_cargo_toml(&plan(&[Surface::Web]));
        assert!(
            toml.contains("domain_demo = { workspace = true }"),
            "domain must be a non-optional dependency: {toml}"
        );
        let domain_line = toml
            .lines()
            .find(|l| l.trim_start().starts_with("domain_demo = "))
            .expect("a domain dependency line");
        assert!(
            !domain_line.contains("optional"),
            "domain must not be optional: {domain_line}"
        );

        let ssr = toml
            .lines()
            .find(|l| l.starts_with("ssr = "))
            .expect("an ssr feature line");
        assert!(
            ssr.contains("\"domain_demo/server\""),
            "the server build must ask for the domain's server capability: {ssr}"
        );

        let hydrate = toml
            .lines()
            .find(|l| l.starts_with("hydrate = "))
            .expect("a hydrate feature line");
        assert!(
            !hydrate.contains("/server") && !hydrate.contains("/sync-server"),
            "hydrate must not turn on a domain server feature: {hydrate}"
        );
    }
}
