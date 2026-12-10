//! `fun dev`: run one app or a set from one cargo invocation, rebuilding and restarting on change.

use std::env::var_os;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::time::Duration;

use fundamental::config::dev_vars_for_app;
use fundamental::config::loader::INSTANCE_ENV;
use fundamental::core::AnyError;
use fundamental_dev::{BuildPlan, DevApp, DevError, DevLoop};
use tracing::{info, instrument};

use super::DevArgs;
use super::dev_instance::DevInstance;
use super::dev_run::DevRun;
use crate::commands::build::native::{
    NativePlatform, build_native_bundle, ensure_mobile_project, ensure_tauri_cli,
    native_crate_name, native_dir,
};
use crate::commands::build::web::{build_islands, build_styles_and_assets};
use crate::helpers::{
    Manifest, Project, cargo_target_dir, record_names, resolve_main_bin, run_program,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext, Surface};

const INTROSPECT: &str = "introspect";

/// Execute `fun dev`.
///
/// # Errors
/// A [`CliError`] for targets [`DevRun::resolve`] refuses (an unknown target, no or an ambiguous
/// app, a surface subset with several apps, an undeclared surface, or native named with another
/// surface), a `names.lock` that cannot be read or written, a failed bundle build, or a dev loop
/// that cannot start.
#[instrument(skip_all, fields(targets = ?args.targets, release = args.release))]
pub(crate) fn run(args: DevArgs, ctx: CommandContext) -> CliResult<()> {
    let project = Project::discover()?;
    let manifest = Manifest::load(&project.manifest_path())?;

    match DevRun::resolve(&manifest, &args.targets)? {
        // A set runs every declared surface of each of its apps.
        DevRun::Set(apps) => run_server_set(&args, &project, &manifest, apps, &[], ctx),
        DevRun::Servers { app, surfaces } => {
            run_server_set(&args, &project, &manifest, vec![app], &surfaces, ctx)
        }
        DevRun::Native { app } => run_native(&args, &project, &manifest, &app, ctx.ui()),
    }
}

/// One cargo invocation, so the set shares one feature resolution and its artifacts.
#[instrument(level = "debug", skip_all, fields(apps = ?apps, surfaces = ?surfaces))]
#[expect(clippy::too_many_arguments, reason = "readability baseline")]
fn run_server_set(
    args: &DevArgs,
    project: &Project,
    manifest: &Manifest,
    apps: Vec<String>,
    surfaces: &[Surface],
    ctx: CommandContext,
) -> CliResult<()> {
    let ui = ctx.ui();

    let web_apps = web_apps(manifest, &apps, surfaces);

    if args.print_cargo_args {
        let plan = build_plan(args, project, manifest, &apps, surfaces, None)?;
        // The only output, so the line can be captured verbatim.
        println!("cargo {}", plan.cargo_args().join(" "));
        return Ok(());
    }

    // Before anything starts, so a names file that cannot be read or written stops here as
    // the error it is. The step before every build records again, for what is mounted later.
    let named = manifest.built_from(&apps);
    for app in &named {
        record_names(project, app, ui)?;
    }

    let instance = DevInstance::up(project.root(), args.local_label.as_deref(), ui)?;
    let plan = build_plan(args, project, manifest, &apps, surfaces, instance.as_ref())?;

    ui.section(match surface_list(surfaces) {
        Some(list) => format!("Running {} [{list}] (Ctrl-C to stop)", apps.join(", ")),
        None => format!("Running {} (Ctrl-C to stop)", apps.join(", ")),
    });
    ui.detail(format!("cargo {}", plan.cargo_args().join(" ")));

    let mut dev = DevLoop::new(project.root(), cargo_target_dir(project.root())?, plan)
        .watch(args.watching())
        .debounce(Duration::from_millis(args.debounce))
        .grace(Duration::from_secs(args.grace));

    if args.watching() {
        let roots = watch_roots(project, &args.watch_paths);
        ui.detail(format!(
            "watching {}",
            roots
                .iter()
                .map(|r| r.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
        dev = dev.watch_roots(roots);
    }

    let css = bundle_bases(manifest, &web_apps);
    let bundled: Vec<String> = css.iter().map(|(app, _)| app.clone()).collect();
    dev = dev.prebuild(prebuild_step(project, named, css, *ui));
    if !bundled.is_empty() {
        dev = with_bundle_steps(dev, project, bundled, args.release, *ui);
    }

    dev.run().map_err(CliError::from)
}

/// The step before every build: the names each of `named` mounts are recorded, so one mounted
/// while `fun dev` runs is in the file its build reads, then the styles and assets of each app
/// in `css` are built.
///
/// `names.lock` lies in a watched tree, so recording a new name starts one more rebuild; that
/// one finds every name recorded and leaves the file untouched, which ends it.
fn prebuild_step(
    project: &Project,
    named: Vec<String>,
    css: Vec<(String, Option<String>)>,
    ui: Ui,
) -> impl Fn() -> Result<(), DevError> + 'static + use<> {
    let project = project.clone();
    move || {
        for app in &named {
            record_names(&project, app, &ui).map_err(dev_error)?;
        }
        // Styles and assets alone, before the islands: they take under a second.
        for (app, css_command) in &css {
            let dist = project.app_dir(app).join("dist");
            build_styles_and_assets(&project, app, css_command.as_deref(), &ui, &dist)
                .map_err(dev_error)?;
        }
        Ok(())
    }
}

/// The bundle must exist before its server starts and be refreshed by a rebuild, so its islands
/// are built in the loop, for each app of `bases`; [`prebuild_step`] builds its styles.
fn with_bundle_steps(
    dev: DevLoop,
    project: &Project,
    bases: Vec<String>,
    release: bool,
    ui: Ui,
) -> DevLoop {
    let project = project.clone();
    let root = project.root().to_path_buf();
    // Islands beside the server: each compiles in its own target directory.
    dev.alongside(move || {
        for app in &bases {
            let dist = project.app_dir(app).join("dist");
            build_islands(&project, app, release, &ui, "hydrate", &dist, &[]).map_err(dev_error)?;
        }
        Ok(())
    })
    .style_only(move |path| is_stylesheet(path.strip_prefix(&root).unwrap_or(path)))
}

/// A `.css` file in a `styles` tree; one elsewhere may be `include_str!`-ed into a binary.
fn is_stylesheet(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "css")
        && path
            .parent()
            .is_some_and(|dir| dir.components().any(|part| part.as_os_str() == "styles"))
}

/// Each app whose bundle is built, with its `css_command`; an instance serves its base's.
fn bundle_bases(manifest: &Manifest, web_apps: &[String]) -> Vec<(String, Option<String>)> {
    let mut css: Vec<(String, Option<String>)> = Vec::new();
    for app in web_apps {
        let base = manifest.base_or_self(app);
        if !css.iter().any(|(built, _)| *built == base) {
            css.push((base, manifest.web_css_command(app)));
        }
    }
    css
}

fn dev_error(error: CliError) -> DevError {
    DevError::Other(AnyError::new(error))
}

fn web_apps(manifest: &Manifest, apps: &[String], surfaces: &[Surface]) -> Vec<String> {
    apps.iter()
        .filter(|app| {
            manifest.has_surface(app, Surface::Web)
                && (surfaces.is_empty() || surfaces.contains(&Surface::Web))
        })
        .cloned()
        .collect()
}

/// One `DevApp` per app, with `[dev] features` when declared, else `introspect` for HTTP apps.
#[instrument(
    level = "debug",
    skip_all,
    fields(apps = ?apps, surfaces = ?surfaces, instance = instance.is_some())
)]
#[expect(clippy::too_many_arguments, reason = "readability baseline")]
fn build_plan(
    args: &DevArgs,
    project: &Project,
    manifest: &Manifest,
    apps: &[String],
    surfaces: &[Surface],
    instance: Option<&DevInstance>,
) -> CliResult<BuildPlan> {
    let declared = manifest.dev_features();

    let dev_apps = apps
        .iter()
        .map(|app| {
            // An instance runs its base's binary, keeping its own name for its variables and origins.
            let base = manifest.instance_base(app);
            let code = base.as_deref().unwrap_or(app);
            let crate_name = code.replace('-', "_");
            // `layer5_witness` produces `witness`, so the binary is resolved from the package.
            let mut dev_app = DevApp::new(app.clone())
                .package(crate_name)
                .bin(resolve_main_bin(project, code)?);
            // Never from a `FUNDAMENTAL_INSTANCE` the shell happens to export.
            if let Some(base) = &base {
                info!(instance = %app, base = %base, "fun dev: running an instance as its base's binary");
                dev_app = dev_app.env(INSTANCE_ENV, app.clone());
            } else {
                dev_app = dev_app.env(INSTANCE_ENV, "");
            }

            let features = declared.clone().unwrap_or_else(|| {
                // `fun build` never enables it, so it is absent from release binaries.
                if manifest.has_surface(app, Surface::Web)
                    || manifest.has_surface(app, Surface::Api)
                {
                    vec![INTROSPECT.to_string()]
                } else {
                    Vec::new()
                }
            });
            for feature in features {
                dev_app = dev_app.feature(feature);
            }

            if let Some(list) = surface_list(surfaces) {
                dev_app = dev_app.env("FUNDAMENTAL_SURFACES", list);
            }
            // For apps scaffolded before the template defaulted to `info`.
            if var_os("RUST_LOG").is_none() {
                dev_app = dev_app.env("RUST_LOG", "info");
            }
            // Applied to this app's child only: the process-wide loader would let the first app win for all.
            dev_app = dev_app.envs(dev_vars_for_app(project.root(), app));
            // Last: the instance's facts of this checkout outrank a value written for another.
            if let Some(instance) = instance {
                dev_app = instance.apply(dev_app);
            }
            Ok(dev_app)
        })
        .collect::<CliResult<Vec<DevApp>>>()?;

    Ok(BuildPlan::new(dev_apps).release(args.release))
}

/// The project's source trees plus `--watch-path`; never the root, which holds volumes and output.
fn watch_roots(project: &Project, extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for dir in ["domain", "crates", "apps", "assets", "styles"] {
        let path = project.root().join(dir);
        if path.exists() {
            roots.push(path);
        }
    }
    for file in ["Cargo.toml", "Cargo.lock", "fun.toml", "fun.local.toml"] {
        let path = project.root().join(file);
        if path.exists() {
            roots.push(path);
        }
    }
    roots.extend(extra.iter().cloned());
    roots
}

/// Record the names the app mounts and build the webview bundle, then `cargo run` on desktop or
/// `cargo tauri ios|android dev` on mobile.
#[instrument(level = "debug", skip(args, project, manifest, ui), fields(platform = ?args.platform, release = args.release))]
fn run_native(
    args: &DevArgs,
    project: &Project,
    manifest: &Manifest,
    app: &str,
    ui: &Ui,
) -> CliResult<()> {
    // Before anything compiles, so the build reads the names it is about to mount.
    record_names(project, &manifest.base_or_self(app), ui)?;
    let css = manifest.web_css_command(app);
    build_native_bundle(project, app, args.release, css.as_deref(), ui)?;

    // The Tauri name comes from the platform, as the label `run_and_check` logs does, so the
    // command that runs and the program its span names cannot disagree.
    match args.platform.tauri_name() {
        None => {
            ui.section(format!("Running {app} native (desktop; Ctrl-C to stop)"));
            let cargo = cargo_run(project, &native_crate_name(app), args.release);
            run_and_check(cargo, args.platform)
        }
        Some(platform) => run_mobile(args, project, app, platform, ui),
    }
}

/// Run `cargo tauri <platform> dev` for `app`, creating the mobile project first when it is
/// missing; `platform` is the Tauri name of `args.platform`.
#[instrument(skip(args, project, ui), fields(release = args.release))]
fn run_mobile(
    args: &DevArgs,
    project: &Project,
    app: &str,
    platform: &str,
    ui: &Ui,
) -> CliResult<()> {
    ensure_tauri_cli()?;
    let dir = native_dir(project, app);
    ensure_mobile_project(&dir, app, platform, args.release, ui)?;

    ui.section(format!("Running {app} native ({platform}; Ctrl-C to stop)"));
    let cargo = cargo_tauri_dev(&dir, platform, args.release, args.device.as_deref());
    run_and_check(cargo, args.platform)
}

/// Run `command` to its end; a program that cannot start or exits non-zero is an error, which
/// the dispatch logs.
///
/// `platform` and the `program` it runs are recorded on the span, so the error the dispatch
/// logs, and the event of a clean exit, follow it.
#[instrument(skip(command), fields(platform = ?platform, program = %program_label(platform)))]
fn run_and_check(mut command: Command, platform: NativePlatform) -> CliResult<()> {
    let program = program_label(platform);
    let status = run_program(&program, &mut command)?;
    check_exit(status, &program)
}

/// The command a platform runs, as the span and the event of a clean exit name it.
fn program_label(platform: NativePlatform) -> String {
    match platform.tauri_name() {
        Some(name) => format!("cargo tauri {name} dev"),
        None => "cargo run".to_owned(),
    }
}

/// Ok on a zero exit; the exit code is carried by the error otherwise.
fn check_exit(status: ExitStatus, program: &str) -> CliResult<()> {
    if status.success() {
        info!(program, "fun dev: the native program exited cleanly");
        return Ok(());
    }
    Err(CliError::DevServerFailed {
        code: status.code().unwrap_or(-1),
    })
}

/// `cargo tauri <platform> dev` in `dir`, with `--release` when asked and the `device` when named.
fn cargo_tauri_dev(dir: &Path, platform: &str, release: bool, device: Option<&str>) -> Command {
    let mut cargo = Command::new("cargo");
    cargo.args(["tauri", platform, "dev"]).current_dir(dir);
    if release {
        cargo.arg("--release");
    }
    if let Some(device) = device {
        cargo.arg(device);
    }
    cargo
}

/// `cargo run -p <name> --bin <name>`, so an auxiliary binary does not make it ambiguous (CLI_022).
fn cargo_run(project: &Project, crate_name: &str, release: bool) -> Command {
    let mut cargo = Command::new("cargo");
    cargo
        .arg("run")
        .arg("-p")
        .arg(crate_name)
        .arg("--bin")
        .arg(crate_name)
        .current_dir(project.root());
    if release {
        cargo.arg("--release");
    }
    default_dev_log(&mut cargo);
    cargo
}

/// A default `RUST_LOG` of `info` when the environment sets none.
fn default_dev_log(cargo: &mut Command) {
    if var_os("RUST_LOG").is_none() {
        cargo.env("RUST_LOG", "info");
    }
}

/// `None` when none were named, meaning every declared surface runs.
fn surface_list(surfaces: &[Surface]) -> Option<String> {
    if surfaces.is_empty() {
        return None;
    }
    Some(
        surfaces
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join(","),
    )
}

#[cfg(test)]
mod tests {
    use std::fs::{create_dir_all, metadata, write};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::slice::from_ref;

    use fundamental_dev::DevError;
    use tempfile::TempDir;

    use super::{
<<<<<<< HEAD
        build_plan, cargo_run, cargo_tauri_dev, is_stylesheet, prebuild_step, run_and_check,
        run_native, run_server_set, watch_roots,
||||||| e6c92fa
        build_plan, cargo_run, cargo_tauri_dev, is_stylesheet, prebuild_step, run_and_check,
        watch_roots,
=======
        build_plan, cargo_run, cargo_tauri_dev, is_stylesheet, prebuild_step, program_label,
        run_and_check, watch_roots,
>>>>>>> origin/main
    };
    use crate::commands::build::native::NativePlatform;
    use crate::commands::dev::dev_args::parse_dev_args;
    use crate::helpers::{Manifest, NamesFile, Project, ShopProject, assert_span, logged};
    use crate::ui::Ui;
    use crate::{CliError, CommandContext, Surface};

    fn project() -> (TempDir, Project) {
        let tmp = TempDir::new().expect("a temporary directory");
        write(tmp.path().join("fun.toml"), "[project]\nname = \"acme\"\n")
            .expect("fun.toml written");
        let project = Project::discover_from(tmp.path()).expect("the project discovered");
        (tmp, project)
    }

    /// A project declaring `fun_toml`, with `apps/www` a crate whose binary is `www`.
    fn www_project(fun_toml: &str) -> (TempDir, Project, Manifest) {
        let tmp = TempDir::new().expect("a temporary directory");
        write(tmp.path().join("fun.toml"), fun_toml).expect("fun.toml written");
        create_dir_all(tmp.path().join("apps/www")).expect("apps/www created");
        write(
            tmp.path().join("apps/www/Cargo.toml"),
            "[package]\nname = \"www\"\n\n[[bin]]\nname = \"www\"\n",
        )
        .expect("apps/www/Cargo.toml written");
        let project = Project::discover_from(tmp.path()).expect("the project discovered");
        let manifest = Manifest::load(&tmp.path().join("fun.toml")).expect("fun.toml loaded");
        (tmp, project, manifest)
    }

    fn args(cargo: &Command) -> Vec<String> {
        cargo
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    const ONE_JOB: &str =
        "fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n";
    const TWO_JOBS: &str = "fundamental::mount_jobs! { LapseHold, SendReminder }\n\
        #[job]\nasync fn lapse_hold() {}\n#[job]\nasync fn send_reminder() {}\n";

    /// The shop project whose app `www` has the library `lib`, with the step `fun dev` runs
    /// before every build of `www`.
    fn shop_with_its_step(lib: &str) -> (ShopProject, impl Fn() -> Result<(), DevError>) {
        let shop = ShopProject::new();
        shop.put("apps/www/src/lib.rs", lib);
        let step = prebuild_step(
            shop.project(),
            vec!["www".to_owned()],
            Vec::new(),
            Ui::new(true),
        );
        (shop, step)
    }

    /// The shop project declaring its app `www` with a web surface, whose `names.lock` holds a
    /// line that is not `<kind> <name>`, so recording its names is refused.
    fn shop_whose_names_cannot_be_recorded() -> (ShopProject, Manifest) {
        let shop = ShopProject::new();
        shop.put(
            "fun.toml",
            "[project]\nname = \"acme\"\n\n[apps.www]\nweb = { port = 3000 }\n",
        );
        shop.put("apps/www/names.lock", "not a name\n");
        let manifest = Manifest::load(&shop.path("fun.toml")).expect("fun.toml loaded");
        (shop, manifest)
    }

    #[test]
    fn running_a_set_of_servers_is_a_span_naming_its_apps_and_surfaces() {
        let (shop, manifest) = shop_whose_names_cannot_be_recorded();
        let args = parse_dev_args(&[]).expect("no arguments parse");

        let (run, logs) = logged(|| {
            run_server_set(
                &args,
                shop.project(),
                &manifest,
                vec!["www".to_owned()],
                &[Surface::Web],
                CommandContext::new(true),
            )
        });

        let err = run.expect_err("the names cannot be recorded");
        assert!(matches!(err, CliError::NamesFileShape { .. }), "{err:?}");
        assert_span(
            &logs,
            "run_server_set",
            &[("apps", "[\"www\"]"), ("surfaces", "[Web]")],
        );
    }

    #[test]
    fn running_a_native_app_is_a_span_naming_the_app_and_its_platform() {
        let (shop, manifest) = shop_whose_names_cannot_be_recorded();
        let args = parse_dev_args(&[]).expect("no arguments parse");

        let (run, logs) =
            logged(|| run_native(&args, shop.project(), &manifest, "www", &Ui::new(true)));

        let err = run.expect_err("the names cannot be recorded");
        assert!(matches!(err, CliError::NamesFileShape { .. }), "{err:?}");
        assert_span(
            &logs,
            "run_native",
            &[("app", "\"www\""), ("platform", "Desktop")],
        );
    }

    #[test]
    fn the_step_before_a_build_records_the_names_the_app_mounts() {
        let (shop, step) = shop_with_its_step(ONE_JOB);
        step().expect("recorded");
        assert_eq!(
            shop.read("apps/www/names.lock"),
            format!("{}job lapse_hold\n", NamesFile::HEADER)
        );
    }

    #[test]
    fn the_step_before_a_rebuild_adds_a_name_mounted_since_the_last_build() {
        let (shop, step) = shop_with_its_step(ONE_JOB);
        step().expect("recorded");
        shop.put("apps/www/src/lib.rs", TWO_JOBS);
        step().expect("recorded again");
        assert_eq!(
            shop.read("apps/www/names.lock"),
            format!("{}job lapse_hold\njob send_reminder\n", NamesFile::HEADER)
        );
    }

    #[test]
    fn the_step_before_a_rebuild_leaves_a_file_that_holds_every_name_untouched() {
        let (shop, step) = shop_with_its_step(ONE_JOB);
        step().expect("recorded");
        let written = || {
            metadata(shop.path("apps/www/names.lock"))
                .and_then(|file| file.modified())
                .expect("the file's time")
        };
        let before = written();
        step().expect("nothing new");
        assert_eq!(written(), before);
    }

    #[test]
    fn cargo_run_selects_the_named_binary() {
        let (_t, project) = project();
        let cargo = cargo_run(&project, "layer0", false);
        let args = args(&cargo);

        let bin = args
            .iter()
            .position(|a| a == "--bin")
            .expect("--bin passed");
        assert_eq!(args.get(bin + 1).map(String::as_str), Some("layer0"));
        let pkg = args.iter().position(|a| a == "-p").expect("-p passed");
        assert_eq!(args.get(pkg + 1).map(String::as_str), Some("layer0"));
        assert_eq!(args.first().map(String::as_str), Some("run"));
    }

    #[test]
    fn cargo_run_appends_release_only_when_asked() {
        let (_t, project) = project();
        assert!(!args(&cargo_run(&project, "layer0", false)).contains(&"--release".to_string()));
        assert!(args(&cargo_run(&project, "layer0", true)).contains(&"--release".to_string()));
    }

    #[test]
    fn cargo_tauri_dev_runs_the_platform_subcommand() {
        let cargo = cargo_tauri_dev(Path::new("/tmp/native"), "android", false, None);
        assert_eq!(args(&cargo), ["tauri", "android", "dev"]);
    }

    #[test]
    fn cargo_tauri_dev_runs_ios_when_asked() {
        let cargo = cargo_tauri_dev(Path::new("/tmp/native"), "ios", false, None);
        assert_eq!(args(&cargo), ["tauri", "ios", "dev"]);
    }

    #[test]
    fn a_mobile_platform_runs_the_program_its_label_names() {
        for platform in [NativePlatform::Ios, NativePlatform::Android] {
            let name = platform
                .tauri_name()
                .expect("a mobile platform has a Tauri name");
            let cargo = cargo_tauri_dev(Path::new("/tmp/native"), name, false, None);
            assert_eq!(
                format!("cargo {}", args(&cargo).join(" ")),
                program_label(platform)
            );
        }
    }

    #[test]
    fn cargo_tauri_dev_runs_in_the_native_dir() {
        let dir = Path::new("/tmp/native");
        let cargo = cargo_tauri_dev(dir, "android", false, None);
        assert_eq!(cargo.get_current_dir(), Some(dir));
    }

    #[test]
    fn cargo_tauri_dev_appends_release_only_when_asked() {
        let dir = Path::new("/tmp/native");
        assert!(!args(&cargo_tauri_dev(dir, "ios", false, None)).contains(&"--release".to_owned()));
        assert!(args(&cargo_tauri_dev(dir, "ios", true, None)).contains(&"--release".to_owned()));
    }

    #[test]
    fn cargo_tauri_dev_names_no_device_when_none_is_given() {
        let cargo = cargo_tauri_dev(Path::new("/tmp/native"), "ios", false, None);
        assert_eq!(args(&cargo).len(), 3);
    }

    #[test]
    fn cargo_tauri_dev_appends_the_device_last() {
        let cargo = cargo_tauri_dev(Path::new("/tmp/native"), "ios", true, Some("iPhone 15"));
        assert_eq!(args(&cargo).last().map(String::as_str), Some("iPhone 15"));
    }

    /// The `run_and_check` span opened naming the platform and its program, and no error
    /// logged: the dispatch in `Cli::run` logs it.
    fn assert_checked_under_its_span_and_nothing_logged_as_an_error(
        logs: &str,
        platform: &str,
        program: &str,
    ) {
        assert_span(
            logs,
            "run_and_check",
            &[("platform", platform), ("program", program)],
        );
        assert!(!logs.contains(" ERROR "), "{logs}");
    }

    #[cfg(unix)]
    #[test]
    fn a_non_zero_exit_is_a_dev_server_failure_with_its_code_left_to_the_dispatch_to_log() {
        use fundamental::core::Error as _;
        let mut command = Command::new("sh");
        command.args(["-c", "exit 3"]);
        let (answer, logs) = logged(|| run_and_check(command, NativePlatform::Desktop));
        let err = answer.expect_err("non-zero exit");
        assert!(matches!(err, CliError::DevServerFailed { code: 3 }));
        assert_eq!(err.error_code(), "CLI_022");
        assert_checked_under_its_span_and_nothing_logged_as_an_error(&logs, "Desktop", "cargo run");
    }

    #[cfg(unix)]
    #[test]
    fn a_zero_exit_is_ok_and_logged_as_a_clean_exit() {
        let mut command = Command::new("sh");
        command.args(["-c", "exit 0"]);
        let (answer, logs) = logged(|| run_and_check(command, NativePlatform::Desktop));
        answer.expect("zero exit");
        assert_checked_under_its_span_and_nothing_logged_as_an_error(&logs, "Desktop", "cargo run");
        assert!(
            logs.contains("fun dev: the native program exited cleanly"),
            "{logs}"
        );
    }

    #[test]
    fn a_program_that_cannot_start_is_a_spawn_error_left_to_the_dispatch_to_log() {
        use fundamental::core::Error as _;
        let command = Command::new("/nonexistent/fun-test-program");
        let (answer, logs) = logged(|| run_and_check(command, NativePlatform::Ios));
        let err = answer.expect_err("cannot start");
        assert!(matches!(err, CliError::CommandSpawn { .. }));
        assert_eq!(err.error_code(), "CLI_032");
        assert_checked_under_its_span_and_nothing_logged_as_an_error(
            &logs,
            "Ios",
            "cargo tauri ios dev",
        );
    }

    #[test]
    fn fun_dev_runs_an_instance_as_its_bases_binary() {
        let (_t, project, manifest) = www_project(
            "[project]\nname = \"acme\"\n\n[apps.www]\nweb = { port = 3000, css_command = \"true\" }\n\n[apps.www_days]\ninstance_of = \"www\"\nweb = { port = 3001 }\n",
        );
        write(project.root().join(".dev.vars.www"), "WHO=www\n").expect(".dev.vars.www written");
        write(project.root().join(".dev.vars.www_days"), "WHO=www_days\n")
            .expect(".dev.vars.www_days written");
        assert!(manifest.has_surface("www_days", Surface::Web));
        assert_eq!(
            manifest.web_css_command("www_days").as_deref(),
            Some("true")
        );
        let args = parse_dev_args(&[]).expect("no arguments parse");
        let plan = build_plan(
            &args,
            &project,
            &manifest,
            &["www".to_owned(), "www_days".to_owned()],
            &[],
            None,
        )
        .expect("a plan");
        let [www, days] = plan.apps() else {
            panic!("two apps: {:?}", plan.apps());
        };
        assert_eq!((www.package.as_str(), www.bin.as_str()), ("www", "www"));
        assert_eq!(
            (days.name.as_str(), days.package.as_str(), days.bin.as_str()),
            ("www_days", "www", "www")
        );
        assert_eq!(
            days.env.get("FUNDAMENTAL_INSTANCE").map(String::as_str),
            Some("www_days")
        );
        assert_eq!(
            www.env.get("FUNDAMENTAL_INSTANCE").map(String::as_str),
            Some(""),
            "an app runs as itself whatever the shell exports"
        );
        assert_eq!(
            days.env.get("WHO").map(String::as_str),
            Some("www_days"),
            "its own variables"
        );
        assert_eq!(www.env.get("WHO").map(String::as_str), Some("www"));
        let selected = plan.cargo_args();
        assert_eq!(
            selected.iter().filter(|arg| *arg == "-p").count(),
            1,
            "{selected:?}"
        );
    }

    #[test]
    fn planning_the_build_is_a_span_naming_the_apps() {
        let (_t, project, manifest) =
            www_project("[project]\nname = \"acme\"\n\n[apps.www]\nweb = { port = 3000 }\n");
        let args = parse_dev_args(&[]).expect("no arguments parse");

        let (plan, logs) = logged(|| {
            build_plan(
                &args,
                &project,
                &manifest,
                &["www".to_owned()],
                &[Surface::Web],
                None,
            )
        });

        plan.expect("a plan");
        assert!(
            logs.contains("build_plan{apps=[\"www\"] surfaces=[Web] instance=false}"),
            "{logs}"
        );
    }

    #[test]
    fn dev_watches_every_settings_file() {
        let (_t, project) = project();
        write(project.root().join("fun.local.toml"), "").expect("fun.local.toml written");
        let roots = watch_roots(&project, &[]);
        for file in ["fun.toml", "fun.local.toml"] {
            assert!(roots.iter().any(|r| r.ends_with(file)), "{file}: {roots:?}");
        }
    }

    #[test]
    fn a_stylesheet_under_a_styles_tree_is_answered_by_the_styles_step_alone() {
        assert!(is_stylesheet(Path::new("domain/brand/styles/brand.css")));
        assert!(is_stylesheet(Path::new("apps/www/styles/input.css")));
        assert!(is_stylesheet(Path::new("styles/app.css")));
        assert!(!is_stylesheet(Path::new("domain/brand/src/lib.rs")));
        assert!(!is_stylesheet(Path::new("crates/ui/src/look.css")));
    }

    #[test]
    fn watch_roots_are_the_source_trees_that_exist() {
        let (_t, project) = project();
        for dir in ["domain", "apps", "assets", "styles", "volumes/sql"] {
            create_dir_all(project.root().join(dir)).expect("a source tree created");
        }

        let roots = watch_roots(&project, &[]);
        assert!(roots.iter().any(|r| r.ends_with("domain")));
        assert!(roots.iter().any(|r| r.ends_with("apps")));
        assert!(roots.iter().any(|r| r.ends_with("fun.toml")));
        assert!(roots.iter().any(|r| r.ends_with("assets")));
        assert!(roots.iter().any(|r| r.ends_with("styles")));
        assert!(
            !roots.iter().any(|r| r.ends_with("volumes")),
            "database volumes must never be walked: {roots:?}"
        );
        assert!(!roots.iter().any(|r| r.ends_with("crates")));
    }

    #[test]
    fn extra_watch_paths_are_appended() {
        let (_t, project) = project();
        let extra = PathBuf::from("/elsewhere/fundamental");
        let roots = watch_roots(&project, from_ref(&extra));
        assert!(roots.contains(&extra));
    }
}
