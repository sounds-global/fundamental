//! [`Unbuilt`], why the fixture's real island bundle was not built.

use std::io::Error as IoError;
use std::path::PathBuf;
use std::process::ExitStatus;

use fundamental::Error;
use fundamental_build::BuildError;

/// Why the real island bundle was not built: a missing piece, named, or a failed step, with its
/// cause.
#[derive(Debug, Error)]
pub(crate) enum Unbuilt {
    /// The toolchain has no standard library for the wasm target.
    #[error(
        code = "NAV_FIXTURE_001",
        message = "a piece of the toolchain is missing: the wasm32-unknown-unknown target, which the toolchain at '{}' does not have; `rustup target add wasm32-unknown-unknown` installs it", sysroot.display(),
        status = 500
    )]
    WasmTarget {
        /// The sysroot of the toolchain the workspace builds with.
        sysroot: PathBuf,
    },

    /// The `wasm-bindgen` the workspace's lockfile names is not installed.
    #[error(
        code = "NAV_FIXTURE_002",
        message = "a piece of the toolchain is missing: {source}",
        status = 500
    )]
    Bindgen {
        /// What the build engine found installed instead.
        #[source]
        source: BuildError,
    },

    /// The fixture's islands crate is not where the fixture keeps it.
    #[error(
        code = "NAV_FIXTURE_003",
        message = "a piece of the fixture is missing: its islands crate, '{}'", manifest.display(),
        status = 500
    )]
    IslandsCrate {
        /// Where its manifest was looked for.
        manifest: PathBuf,
    },

    /// `rustc` could not be started.
    #[error(
        code = "NAV_FIXTURE_004",
        message = "a piece of the toolchain is missing: rustc, which could not be started: {source}",
        status = 500
    )]
    RustcLaunch {
        /// Why it could not be started.
        #[source]
        source: IoError,
    },

    /// `rustc` started and failed.
    #[error(
        code = "NAV_FIXTURE_005",
        message = "`rustc {args}` failed ({status}): {stderr}",
        status = 500
    )]
    RustcFailed {
        /// The arguments it was run with.
        args: String,
        /// How it exited.
        status: ExitStatus,
        /// What it wrote to stderr, trimmed.
        stderr: String,
    },

    /// The build engine failed.
    #[error(
        code = "NAV_FIXTURE_006",
        message = "the build failed: {source}",
        status = 500
    )]
    Failed {
        /// Why.
        #[source]
        source: BuildError,
    },

    /// The running test binary's own path could not be read, so the target directory it was
    /// built in is unknown.
    #[error(
        code = "NAV_FIXTURE_008",
        message = "the running test binary's path cannot be read: {source}",
        status = 500
    )]
    TestBinary {
        /// Why.
        #[source]
        source: IoError,
    },

    /// A file beside the bundle could not be read or written.
    #[error(
        code = "NAV_FIXTURE_007",
        message = "'{}': {source}", path.display(),
        status = 500
    )]
    Io {
        /// The file.
        path: PathBuf,
        /// Why.
        #[source]
        source: IoError,
    },
}

impl Unbuilt {
    /// [`Unbuilt::Io`]: `path` could not be read or written, `source` saying why.
    pub(crate) fn io(path: impl Into<PathBuf>, source: IoError) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
