//! The fixture's real island bundle: its islands crate compiled to wasm by the framework's build
//! engine, bound by the `wasm-bindgen` the workspace's lockfile names, once per test run.

use std::env::{current_exe, var};
use std::fs::{self, File};
use std::io::{Error as IoError, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::sync::{Arc, OnceLock};

use fundamental::web::{Router, StaticAsset};
use fundamental_build::{BuildError, IslandsCrate, WasmBuild, locked_bindgen_cli};
use tracing::{info, instrument, warn};

use crate::bundle::{BUNDLE, WASM};
use crate::unbuilt::Unbuilt;

/// The target the browser bundle is compiled for.
const WASM_TARGET: &str = "wasm32-unknown-unknown";

/// The fixture's package; its islands crate is `<package>_islands`, in `islands/`.
const FIXTURE: &str = "fundamental_navigator_fixture";

/// The bundle's name, which puts its module at [`BUNDLE`] and its wasm at [`WASM`].
const OUT_NAME: &str = "app";

/// The real bundle's module and wasm, as they are served.
pub(crate) struct RealBundle {
    js: Vec<u8>,
    wasm: Vec<u8>,
}

impl RealBundle {
    /// The bundle, built the first time this process asks, and compiled at most once per run.
    ///
    /// # Errors
    /// What is missing from the toolchain, or why the build failed, shared by every ask of this
    /// process.
    pub(crate) fn built() -> Result<&'static Self, Arc<Unbuilt>> {
        static BUILT: OnceLock<Result<RealBundle, Arc<Unbuilt>>> = OnceLock::new();
        BUILT
            .get_or_init(|| Self::build().map_err(Arc::new))
            .as_ref()
            .map_err(Arc::clone)
    }

    /// `router`, serving the module at [`BUNDLE`] and the wasm at [`WASM`].
    pub(crate) fn serve<S>(&self, router: Router<S>) -> Router<S>
    where
        S: Clone + Send + Sync + 'static,
    {
        router
            .static_asset(
                BUNDLE,
                StaticAsset::typed(self.js.clone(), "text/javascript; charset=utf-8"),
            )
            .static_asset(
                WASM,
                StaticAsset::typed(self.wasm.clone(), "application/wasm"),
            )
    }

    /// Builds the bundle into the target directory, unless a test of this run already did.
    ///
    /// Nextest runs each test in a process of its own; a lock beside the bundle lets one of them
    /// build while the others wait, and a stamp naming the run lets the others take what it built.
    #[instrument(err)]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    fn build() -> Result<Self, Unbuilt> {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace = fixture.join("../../..");
        let target = target_dir()?;
        let out = target.join("navigator_fixture");
        let _held = hold(&out)?;
        once_per_run(&out, || {
            compile(fixture, &workspace, &target.join("wasm"), &out)
        })?;
        Self::read(&out)
    }

    /// The bundle `out` holds.
    ///
    /// # Errors
    /// [`Unbuilt::Io`] when its module or its wasm cannot be read.
    #[instrument(skip_all, fields(out = %out.display()), err)]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the span's expansion and each tracing event's are counted"
    )]
    fn read(out: &Path) -> Result<Self, Unbuilt> {
        let read = |name: String| {
            let path = out.join(name);
            fs::read(&path).map_err(|source| Unbuilt::io(&path, source))
        };
        Ok(Self {
            js: read(format!("{OUT_NAME}.js"))?,
            wasm: read(format!("{OUT_NAME}_bg.wasm"))?,
        })
    }
}

/// Holds the bundle's directory `out`, made if it is not there, for this process alone until
/// the returned lock is dropped: another test's process building or reading it waits.
///
/// # Errors
/// [`Unbuilt::Io`] when the directory or its lock file cannot be made or locked.
#[instrument(skip_all, fields(out = %out.display()), err)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
fn hold(out: &Path) -> Result<File, Unbuilt> {
    fs::create_dir_all(out).map_err(|source| Unbuilt::io(out, source))?;
    let path = out.join("build.lock");
    let lock = File::create(&path).map_err(|source| Unbuilt::io(&path, source))?;
    lock.lock().map_err(|source| Unbuilt::io(&path, source))?;
    Ok(lock)
}

/// Runs `compile` unless the bundle in `out` was built in this test run, and stamps it so.
///
/// # Errors
/// What `compile` fails with, and [`Unbuilt::Io`] when the stamp cannot be written.
#[instrument(skip_all, fields(out = %out.display()), err)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
fn once_per_run(out: &Path, compile: impl FnOnce() -> Result<(), Unbuilt>) -> Result<(), Unbuilt> {
    let stamp = out.join("built-for-run");
    let run = run_id();
    if built_for(&stamp, &run) {
        info!(%run, "the real island bundle was built earlier in this run");
        return Ok(());
    }
    compile()?;
    fs::write(&stamp, &run).map_err(|source| Unbuilt::io(&stamp, source))?;
    info!(%run, "the real island bundle is built");
    Ok(())
}

/// Compiles the fixture's islands crate to wasm in `wasm_target_dir` and binds it into `out`,
/// with the framework's build engine, as `fun build` builds an app's.
///
/// # Errors
/// [`Unbuilt::WasmTarget`], [`Unbuilt::Bindgen`] or [`Unbuilt::IslandsCrate`] naming a missing
/// piece, before anything is compiled; [`Unbuilt::RustcLaunch`] or [`Unbuilt::RustcFailed`]
/// when the toolchain cannot be asked for its sysroot; [`Unbuilt::Failed`] when the build fails.
#[instrument(
    skip_all,
    fields(
        fixture = %fixture.display(),
        workspace = %workspace.display(),
        wasm_target_dir = %wasm_target_dir.display(),
        out = %out.display(),
    ),
    err
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
fn compile(
    fixture: &Path,
    workspace: &Path,
    wasm_target_dir: &Path,
    out: &Path,
) -> Result<(), Unbuilt> {
    if let Some(missing) = missing_wasm_target(&sysroot(workspace)?) {
        return Err(missing);
    }
    let bindgen =
        locked_bindgen_cli(&workspace.join("Cargo.lock")).map_err(|source| match source {
            BuildError::BindgenUnlocked { .. } => Unbuilt::Bindgen { source },
            other => Unbuilt::Failed { source: other },
        })?;
    let islands = IslandsCrate::of_app(fixture, FIXTURE).ok_or_else(|| Unbuilt::IslandsCrate {
        manifest: fixture.join("islands/Cargo.toml"),
    })?;
    WasmBuild::new(
        islands.manifest_path(),
        wasm_target_dir,
        out,
        islands.crate_name(),
    )
    .out_name(OUT_NAME)
    .feature("hydrate")
    .bindgen(bindgen)
    .build()
    .map_err(|source| Unbuilt::Failed { source })?;
    Ok(())
}

/// The sysroot of the toolchain the workspace builds with.
///
/// # Errors
/// [`Unbuilt::RustcLaunch`] when `rustc` cannot be started, and [`Unbuilt::RustcFailed`],
/// with its exit status and stderr, when it fails.
#[instrument(skip_all, fields(workspace = %workspace.display()), err)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
fn sysroot(workspace: &Path) -> Result<PathBuf, Unbuilt> {
    rustc(workspace, &["--print", "sysroot"]).map(PathBuf::from)
}

/// What `rustc` with `args`, run in `workspace`, writes to stdout, trimmed.
///
/// # Errors
/// [`Unbuilt::RustcLaunch`] when it cannot be started, and [`Unbuilt::RustcFailed`], with its
/// exit status and stderr, when it exits with a failure.
fn rustc(workspace: &Path, args: &[&str]) -> Result<String, Unbuilt> {
    let output = Command::new("rustc")
        .args(args)
        .current_dir(workspace)
        .output()
        .map_err(|source| Unbuilt::RustcLaunch { source })?;
    if !output.status.success() {
        return Err(Unbuilt::RustcFailed {
            args: args.join(" "),
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// [`Unbuilt::WasmTarget`] when the toolchain at `sysroot` has no standard library for
/// [`WASM_TARGET`].
fn missing_wasm_target(sysroot: &Path) -> Option<Unbuilt> {
    let libraries = sysroot
        .join("lib")
        .join("rustlib")
        .join(WASM_TARGET)
        .join("lib");
    (!libraries.is_dir()).then(|| Unbuilt::WasmTarget {
        sysroot: sysroot.to_path_buf(),
    })
}

/// The target directory the running test binary was built in, `<target>/<profile>/deps/<binary>`.
///
/// # Errors
/// [`Unbuilt::Io`] when the binary's own path cannot be read, or is in no target directory.
#[instrument(err)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
fn target_dir() -> Result<PathBuf, Unbuilt> {
    let binary = current_exe().map_err(|source| Unbuilt::io("the test binary", source))?;
    target_of(&binary).ok_or_else(|| {
        Unbuilt::io(
            &binary,
            IoError::other("the test binary is in no cargo target directory"),
        )
    })
}

/// The target directory `binary` sits in, three levels up.
fn target_of(binary: &Path) -> Option<PathBuf> {
    binary.ancestors().nth(3).map(Path::to_path_buf)
}

/// The test run this process belongs to: nextest's run, or under `cargo test` this process.
fn run_id() -> String {
    var("NEXTEST_RUN_ID").unwrap_or_else(|error| {
        let run = format!("process {}", process::id());
        info!(
            %error,
            %run,
            "NEXTEST_RUN_ID is not set; the real island bundle is built once for this process"
        );
        run
    })
}

/// Whether the bundle beside `stamp` was built in `run`; a stamp that is there but cannot be
/// read counts as not built, and is logged.
fn built_for(stamp: &Path, run: &str) -> bool {
    match fs::read_to_string(stamp) {
        Ok(built) => built == run,
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => {
            warn!(
                stamp = %stamp.display(),
                %error,
                "the real island bundle's stamp cannot be read; it is built again"
            );
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::{
        Unbuilt, WASM_TARGET, built_for, missing_wasm_target, once_per_run, rustc, target_of,
    };

    #[test]
    fn a_toolchain_without_the_wasm_target_is_told_which_target_and_how_to_add_it() {
        let sysroot = tempfile::tempdir().expect("a toolchain");
        let missing = missing_wasm_target(sysroot.path()).expect("the target is missing");
        assert!(
            matches!(&missing, Unbuilt::WasmTarget { sysroot: at } if at == sysroot.path()),
            "{missing}"
        );
        let message = missing.to_string();
        assert!(
            message.starts_with(
                "a piece of the toolchain is missing: the wasm32-unknown-unknown target"
            ),
            "{message}"
        );
        assert!(
            message.contains(&format!("rustup target add {WASM_TARGET}")),
            "{message}"
        );
        assert!(
            message.contains(&sysroot.path().display().to_string()),
            "{message}"
        );
    }

    #[test]
    fn a_toolchain_with_the_wasm_target_misses_nothing() {
        let sysroot = tempfile::tempdir().expect("a toolchain");
        let libraries = sysroot
            .path()
            .join("lib/rustlib")
            .join(WASM_TARGET)
            .join("lib");
        fs::create_dir_all(&libraries).expect("the target's libraries");
        assert!(missing_wasm_target(sysroot.path()).is_none());
    }

    #[test]
    fn a_failing_rustc_is_told_with_its_status_and_its_own_error() {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR"));
        let failed = rustc(workspace, &["--print", "no-such-thing"]).expect_err("rustc fails");
        let Unbuilt::RustcFailed {
            args,
            status,
            stderr,
        } = &failed
        else {
            panic!("a failure of rustc's own: {failed}");
        };
        assert_eq!(args, "--print no-such-thing");
        assert!(!status.success());
        assert!(stderr.contains("no-such-thing"), "{stderr}");
        assert!(failed.to_string().contains(stderr.as_str()), "{failed}");
    }

    #[test]
    fn a_bundle_counts_as_built_only_for_the_run_that_built_it() {
        let out = tempfile::tempdir().expect("the bundle's directory");
        let stamp = out.path().join("built-for-run");
        assert!(!built_for(&stamp, "run a"), "nothing built yet");
        fs::write(&stamp, "run a").expect("the stamp");
        assert!(built_for(&stamp, "run a"));
        assert!(!built_for(&stamp, "run b"));
    }

    #[test]
    fn an_unreadable_stamp_counts_as_not_built() {
        let out = tempfile::tempdir().expect("the bundle's directory");
        let stamp = out.path().join("built-for-run");
        fs::create_dir(&stamp).expect("a stamp that cannot be read as a file");
        assert!(!built_for(&stamp, "run a"));
    }

    #[test]
    fn the_bundle_is_compiled_once_in_a_run() {
        let out = tempfile::tempdir().expect("the bundle's directory");
        let mut compiled = 0;
        for _ in 0..3 {
            once_per_run(out.path(), || {
                compiled += 1;
                Ok(())
            })
            .expect("the bundle");
        }
        assert_eq!(compiled, 1);
    }

    #[test]
    fn a_failed_compile_is_compiled_again_on_the_next_ask() {
        let out = tempfile::tempdir().expect("the bundle's directory");
        let failed = once_per_run(out.path(), || {
            Err(Unbuilt::IslandsCrate {
                manifest: out.path().join("islands/Cargo.toml"),
            })
        });
        assert!(failed.is_err());
        let mut compiled = 0;
        once_per_run(out.path(), || {
            compiled += 1;
            Ok(())
        })
        .expect("the bundle");
        assert_eq!(compiled, 1);
    }

    #[test]
    fn the_target_directory_holds_the_profile_that_holds_the_test_binary() {
        assert_eq!(
            target_of(Path::new("/work/target/debug/deps/a_test-0123")),
            Some(Path::new("/work/target").to_path_buf())
        );
    }
}
