//! The fixture's real island bundle: its islands crate compiled to wasm by the framework's build
//! engine, bound by the `wasm-bindgen` the workspace's lockfile names, once per test run.

use std::fmt;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use fundamental::web::{Router, StaticAsset};
use fundamental_build::{BuildError, IslandsCrate, WasmBuild, locked_bindgen_cli};
use tracing::{info, instrument};

use crate::bundle::{BUNDLE, WASM};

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
    /// What is missing from the toolchain, or why the build failed, in words.
    pub(crate) fn built() -> Result<&'static Self, &'static str> {
        static BUILT: OnceLock<Result<RealBundle, String>> = OnceLock::new();
        BUILT
            .get_or_init(|| Self::build().map_err(|unbuilt| unbuilt.to_string()))
            .as_ref()
            .map_err(String::as_str)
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
    #[instrument]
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
/// [`Unbuilt::Missing`] naming a missing piece of the toolchain, before anything is compiled;
/// [`Unbuilt::Failed`] when the build fails.
fn compile(
    fixture: &Path,
    workspace: &Path,
    wasm_target_dir: &Path,
    out: &Path,
) -> Result<(), Unbuilt> {
    if let Some(missing) = missing_wasm_target(&sysroot(workspace)?) {
        return Err(Unbuilt::Missing(missing));
    }
    let bindgen =
        locked_bindgen_cli(&workspace.join("Cargo.lock")).map_err(|error| match error {
            BuildError::BindgenUnlocked { .. } => Unbuilt::Missing(error.to_string()),
            other => Unbuilt::Failed(other),
        })?;
    let islands = IslandsCrate::of_app(fixture, FIXTURE).ok_or_else(|| {
        Unbuilt::Missing(format!(
            "the fixture's islands crate, {}",
            fixture.join("islands/Cargo.toml").display()
        ))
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
    .map_err(Unbuilt::Failed)?;
    Ok(())
}

/// The sysroot of the toolchain the workspace builds with.
///
/// # Errors
/// [`Unbuilt::Missing`] when `rustc` cannot be run.
fn sysroot(workspace: &Path) -> Result<PathBuf, Unbuilt> {
    let output = Command::new("rustc")
        .args(["--print", "sysroot"])
        .current_dir(workspace)
        .output()
        .map_err(|error| Unbuilt::Missing(format!("rustc, which could not be run: {error}")))?;
    Ok(PathBuf::from(
        String::from_utf8_lossy(&output.stdout).trim(),
    ))
}

/// What to say when the toolchain at `sysroot` has no standard library for [`WASM_TARGET`].
fn missing_wasm_target(sysroot: &Path) -> Option<String> {
    let libraries = sysroot
        .join("lib")
        .join("rustlib")
        .join(WASM_TARGET)
        .join("lib");
    (!libraries.is_dir()).then(|| {
        format!(
            "the {WASM_TARGET} target, which the toolchain at {} does not have; \
             `rustup target add {WASM_TARGET}` installs it",
            sysroot.display()
        )
    })
}

/// The target directory the running test binary was built in, `<target>/<profile>/deps/<binary>`.
///
/// # Errors
/// [`Unbuilt::Io`] when the binary's own path cannot be read, or is in no target directory.
fn target_dir() -> Result<PathBuf, Unbuilt> {
    let binary =
        std::env::current_exe().map_err(|source| Unbuilt::io("the test binary", source))?;
    target_of(&binary).ok_or_else(|| {
        Unbuilt::io(
            &binary,
            io::Error::other("the test binary is in no cargo target directory"),
        )
    })
}

/// The target directory `binary` sits in, three levels up.
fn target_of(binary: &Path) -> Option<PathBuf> {
    binary.ancestors().nth(3).map(Path::to_path_buf)
}

/// The test run this process belongs to: nextest's run, or under `cargo test` this process.
fn run_id() -> String {
    std::env::var("NEXTEST_RUN_ID").unwrap_or_else(|_| format!("process {}", std::process::id()))
}

/// Whether the bundle beside `stamp` was built in `run`.
fn built_for(stamp: &Path, run: &str) -> bool {
    fs::read_to_string(stamp).is_ok_and(|built| built == run)
}

/// Why the real bundle was not built.
#[derive(Debug)]
enum Unbuilt {
    /// A piece of the toolchain is missing; it is named.
    Missing(String),
    /// The build engine failed.
    Failed(BuildError),
    /// A file beside the bundle could not be read or written.
    Io {
        /// The file.
        path: PathBuf,
        /// Why.
        source: io::Error,
    },
}

impl Unbuilt {
    fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

impl fmt::Display for Unbuilt {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(what) => {
                write!(formatter, "a piece of the toolchain is missing: {what}")
            }
            Self::Failed(error) => write!(formatter, "the build failed: {error}"),
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::{Unbuilt, WASM_TARGET, built_for, missing_wasm_target, once_per_run, target_of};

    #[test]
    fn a_toolchain_without_the_wasm_target_is_told_which_target_and_how_to_add_it() {
        let sysroot = tempfile::tempdir().expect("a toolchain");
        let missing = missing_wasm_target(sysroot.path()).expect("the target is missing");
        assert!(missing.contains(WASM_TARGET), "{missing}");
        assert!(
            missing.contains(&format!("rustup target add {WASM_TARGET}")),
            "{missing}"
        );
        assert!(
            Unbuilt::Missing(missing).to_string().starts_with(
                "a piece of the toolchain is missing: the wasm32-unknown-unknown target"
            )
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
        assert_eq!(missing_wasm_target(sysroot.path()), None);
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
        let failed = once_per_run(out.path(), || Err(Unbuilt::Missing("a tool".to_owned())));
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
