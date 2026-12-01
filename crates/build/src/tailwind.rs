//! The pinned Tailwind CSS standalone binary a web app's `css_command` runs, checked against
//! the release's published digest before every use.

use std::env::temp_dir;
use std::fs::{
    Permissions, create_dir_all, read, read_to_string, remove_dir_all, remove_file, rename,
    set_permissions, write,
};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, id};
use std::sync::atomic::{AtomicU32, Ordering};

use sha2::{Digest, Sha256};
use tracing::field::{Empty, display};
use tracing::{Span, debug, instrument, warn};

use crate::BuildError;

type Result<T> = std::result::Result<T, BuildError>;

/// The Tailwind release every project's stylesheet is built with.
pub const VERSION: &str = "4.1.11";

/// SHA-256 of each platform's standalone binary, as the release's `sha256sums.txt` publishes it.
const DIGESTS: [(&str, &str); 4] = [
    (
        "linux-arm64",
        "0409aa4222969f47fa6f4160fe5387e79bf7269e7afe0e8b22f7532c98e1d314",
    ),
    (
        "linux-x64",
        "64805b84af4292e043ea6f86d242f191c0ac75359c1a498455dfe6c642afdbab",
    ),
    (
        "macos-arm64",
        "f5984b9c005c3e67841c33906c7a7c92e85e405f61e029e9bb62e880dd662e79",
    ),
    (
        "macos-x64",
        "76e27326506d10d50e65b751795f0537f9304ecb100abe835ec138c41774f38c",
    ),
];

/// The directory holding the pinned `tailwindcss`: an installed one whose digest matches,
/// otherwise the cached copy, fetched when missing.
///
/// # Errors
/// [`BuildError::Tailwind`] when this platform has no pinned binary, no cache directory is known, the
/// download fails, or the binary's digest is not the published one; [`BuildError::TailwindIo`]
/// when the cached binary cannot be read, or the cache directory or the download cannot be
/// written; [`BuildError::TailwindSpawn`] when the `curl` that fetches it cannot be started.
pub fn pinned_dir() -> Result<PathBuf> {
    let platform = platform(std::env::consts::OS, std::env::consts::ARCH)?;
    let digest = digest_for(&platform)?;
    let env_bin = std::env::var_os("TAILWINDCSS_BIN");
    let path = std::env::var_os("PATH");
    if let Some(dir) = installed_dir(env_bin.as_deref(), path.as_deref(), digest) {
        return Ok(dir);
    }
    let dir = cache_root()?.join("tailwindcss").join(VERSION);
    let binary = dir.join("tailwindcss");
    if binary.is_file() && digest_of(&binary)? == digest {
        return Ok(dir);
    }
    fetch(&platform, digest, &dir)?;
    Ok(dir)
}

/// Builds the stylesheet `input` describes into `output` with the pinned `tailwindcss`, its
/// `@source` lines read from `input`'s directory.
///
/// # Errors
/// [`BuildError::Tailwind`] or [`BuildError::TailwindIo`] when the pinned binary cannot be had
/// (see [`pinned_dir`]); [`BuildError::TailwindSpawn`] when it cannot be started;
/// [`BuildError::Tailwind`] when it refuses the input; [`BuildError::TailwindIo`] when its
/// scratch `TMPDIR` cannot be made.
#[instrument(skip_all, fields(input = %input.display()))]
pub fn compile(input: &Path, output: &Path) -> Result<()> {
    run(
        &pinned_dir()?.join("tailwindcss"),
        input,
        output,
        &temp_dir(),
    )
}

/// The stylesheet of the utilities `sources` name, over Tailwind's own theme, without preflight.
///
/// # Errors
/// As [`compile`], [`BuildError::TailwindSpawn`] among them when a program it needs cannot be
/// started, and [`BuildError::TailwindIo`] when the scratch directory cannot be made or written,
/// or the stylesheet cannot be read back.
#[instrument(skip_all, fields(sources = sources.len()))]
pub fn utilities(sources: &[&Path]) -> Result<String> {
    utilities_in(&temp_dir(), sources, compile)
}

/// [`utilities`] with its scratch directory under `scratch_root` and its stylesheet built by
/// `compile`; the scratch directory is removed on every path out.
#[instrument(
    skip_all,
    fields(scratch_root = %scratch_root.display(), sources = sources.len(), dir = Empty)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
fn utilities_in(
    scratch_root: &Path,
    sources: &[&Path],
    compile: impl FnOnce(&Path, &Path) -> Result<()>,
) -> Result<String> {
    let dir = ScratchDir::create(scratch_root, "fundamental-tailwind")?;
    Span::current().record("dir", display(dir.path().display()));
    let input = dir.path().join("input.css");
    let output = dir.path().join("output.css");
    write(&input, utilities_input(sources)).map_err(|e| BuildError::tailwind_io(&input, e))?;
    compile(&input, &output)?;
    let css = read_to_string(&output).map_err(|e| BuildError::tailwind_io(&output, e))?;
    debug!(bytes = css.len(), "utilities stylesheet read back");
    Ok(css)
}

/// The `input.css` of [`utilities`]: Tailwind's theme and utilities, and one `@source` line for
/// each of `sources`.
fn utilities_input(sources: &[&Path]) -> String {
    let lines: String = sources
        .iter()
        .map(|source| format!("@source \"{}\";\n", source.display()))
        .collect();
    format!("@import \"tailwindcss/theme.css\";\n@import \"tailwindcss/utilities.css\";\n{lines}")
}

/// Runs `binary` on `input` with a temp directory of its own under `scratch_root`: the
/// standalone `tailwindcss` is a Bun executable that extracts its native addon to a fixed name
/// under the temp directory, so two processes sharing one race on that file and one fails to
/// load it. The directory is `binary`'s `TMPDIR`, `binary` runs from `input`'s directory, and
/// the directory is removed on every path out.
#[instrument(
    skip_all,
    fields(binary = %binary.display(), input = %input.display(), temp_dir = Empty)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the span's expansion and each tracing event's are counted"
)]
fn run(binary: &Path, input: &Path, output: &Path, scratch_root: &Path) -> Result<()> {
    let temp_dir = ScratchDir::create(scratch_root, "fundamental-tailwind-tmp")?;
    Span::current().record("temp_dir", display(temp_dir.path().display()));
    let ran = Command::new(binary)
        .env("TMPDIR", temp_dir.path())
        .arg("--input")
        .arg(input)
        .arg("--output")
        .arg(output)
        .current_dir(input.parent().unwrap_or_else(|| Path::new(".")))
        .output()
        .map_err(|e| BuildError::tailwind_spawn(binary, e))?;
    if !ran.status.success() {
        let said = String::from_utf8_lossy(&ran.stderr);
        return Err(BuildError::tailwind(
            input.display().to_string(),
            format!("tailwindcss refused it: {}", said.trim()),
        ));
    }
    debug!(output = %output.display(), "stylesheet compiled");
    Ok(())
}

/// A scratch directory this process made and owns: it is removed when the guard drops, so
/// every path out of its holder, early returns included, cleans it up.
///
/// `tempfile::TempDir` would do the same, but it is only a dev-dependency here, and its `Drop`
/// ignores a failed removal without a word.
struct ScratchDir(PathBuf);

impl ScratchDir {
    /// Makes a directory under `root` no other call in this process or any other names.
    #[instrument(skip_all, fields(root = %root.display(), prefix = %prefix, dir = Empty))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "straight-line; the span's and the event's expansions are counted"
    )]
    fn create(root: &Path, prefix: &str) -> Result<Self> {
        let dir = unique_path(root, prefix);
        Span::current().record("dir", display(dir.display()));
        create_dir_all(&dir).map_err(|e| BuildError::tailwind_io(&dir, e))?;
        debug!("scratch directory made");
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchDir {
    /// Removes the directory, warning when it is left behind.
    fn drop(&mut self) {
        if let Err(error) = remove_dir_all(&self.0) {
            warn!(dir = %self.0.display(), %error, "the scratch directory was left behind");
        }
    }
}

/// A download file this fetch owns: it is removed when the guard drops, so every path out of
/// the fetch that does not install it, early returns included, leaves nothing behind.
///
/// [`install`](Self::install) hands the file over by renaming it, after which the guard removes
/// nothing.
struct PartialDownload {
    path: PathBuf,
    installed: bool,
}

impl PartialDownload {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            installed: false,
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    /// Renames the download to `binary`. When the rename fails the file is still the guard's,
    /// and is removed on drop.
    #[instrument(skip_all, fields(path = %self.path.display(), binary = %binary.display()))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "straight-line; the span's and the event's expansions are counted"
    )]
    fn install(mut self, binary: &Path) -> Result<()> {
        rename(&self.path, binary).map_err(|e| BuildError::tailwind_io(binary, e))?;
        self.installed = true;
        debug!("download installed");
        Ok(())
    }
}

impl Drop for PartialDownload {
    /// Removes the download unless it was installed, warning when it is left behind. A download
    /// curl never wrote is nothing to remove.
    fn drop(&mut self) {
        if !self.installed {
            remove_partial(&self.path);
        }
    }
}

/// Removes the partial download at `path`. A removal that fails is warned about and left there,
/// so the fetch's own error stays the one its caller sees; a download curl never wrote is
/// nothing to remove.
#[instrument(skip_all, fields(path = %path.display()))]
#[expect(
    clippy::cognitive_complexity,
    reason = "one match; the span's expansion and each tracing event's are counted"
)]
fn remove_partial(path: &Path) {
    match remove_file(path) {
        Ok(()) => debug!("partial download removed"),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            debug!("no partial download to remove");
        }
        Err(error) => warn!(path = %path.display(), %error, "the partial download was left behind"),
    }
}

/// A path under `root` that no other call in this process or any other names: `prefix`, the
/// process id and a per-process count.
fn unique_path(root: &Path, prefix: &str) -> PathBuf {
    static RUN: AtomicU32 = AtomicU32::new(0);
    root.join(format!(
        "{prefix}-{}-{}",
        id(),
        RUN.fetch_add(1, Ordering::Relaxed)
    ))
}

/// The directory of an installed `tailwindcss` whose SHA-256 is `digest`: `env_bin` first, then
/// each `PATH` entry; `env_bin` counts only when its file is named `tailwindcss`.
fn installed_dir(
    env_bin: Option<&std::ffi::OsStr>,
    path: Option<&std::ffi::OsStr>,
    digest: &str,
) -> Option<PathBuf> {
    let named = env_bin
        .map(PathBuf::from)
        .filter(|bin| bin.file_name().is_some_and(|name| name == "tailwindcss"))
        .and_then(|bin| bin.parent().map(Path::to_path_buf));
    named
        .into_iter()
        .chain(
            path.map(|p| std::env::split_paths(p).collect::<Vec<_>>())
                .unwrap_or_default(),
        )
        .find(|dir| {
            let binary = dir.join("tailwindcss");
            binary.is_file() && digest_of(&binary).is_ok_and(|d| d == digest)
        })
}

fn platform(os: &str, arch: &str) -> Result<String> {
    let os = match os {
        "linux" => "linux",
        "macos" => "macos",
        other => return Err(unsupported(other, arch)),
    };
    let arch = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => return Err(unsupported(os, other)),
    };
    Ok(format!("{os}-{arch}"))
}

fn digest_for(platform: &str) -> Result<&'static str> {
    DIGESTS
        .iter()
        .find(|(pinned, _)| *pinned == platform)
        .map(|(_, digest)| *digest)
        .ok_or_else(|| {
            BuildError::tailwind(
                "tailwindcss",
                format!("no pinned {VERSION} binary for {platform}"),
            )
        })
}

fn unsupported(os: &str, arch: &str) -> BuildError {
    BuildError::tailwind(
        "tailwindcss",
        format!("Tailwind {VERSION} has no standalone binary pinned for {os} on {arch}"),
    )
}

fn cache_root() -> Result<PathBuf> {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .map(|base| base.join("fundamental"))
        .ok_or_else(|| {
            BuildError::tailwind(
                "tailwindcss",
                "neither XDG_CACHE_HOME nor HOME names a cache directory",
            )
        })
}

/// Downloads the release binary and moves it in only once its digest is the published one.
#[instrument(skip_all, fields(platform = %platform, dir = %dir.display()))]
fn fetch(platform: &str, digest: &str, dir: &Path) -> Result<()> {
    create_dir_all(dir).map_err(|e| BuildError::tailwind_io(dir, e))?;
    let url = format!(
        "https://github.com/tailwindlabs/tailwindcss/releases/download/v{VERSION}/tailwindcss-{platform}"
    );
    let partial = PartialDownload::new(partial_in(dir));
    let status = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--retry",
            "2",
            "--output",
        ])
        .arg(partial.path())
        .arg(&url)
        .status()
        .map_err(|e| BuildError::tailwind_spawn("curl", e))?;
    if !status.success() {
        return Err(BuildError::tailwind(
            "curl",
            format!("could not fetch {url}; check the network and run it again"),
        ));
    }
    verify_and_install(partial, &url, digest, dir)
}

/// Checks the download's digest, marks it executable and moves it in as `dir/tailwindcss`. The
/// guard removes the download on every path that does not install it.
#[instrument(skip_all, fields(url = %url, dir = %dir.display()))]
fn verify_and_install(partial: PartialDownload, url: &str, digest: &str, dir: &Path) -> Result<()> {
    let fetched = digest_of(partial.path())?;
    if fetched != digest {
        return Err(BuildError::tailwind(
            url,
            format!("the download's SHA-256 is {fetched}, not the published {digest}; refused"),
        ));
    }
    make_executable(partial.path())?;
    partial.install(&dir.join("tailwindcss"))
}

/// This fetch's own download file, so two fetches at once, in one process or two, never share
/// one.
fn partial_in(dir: &Path) -> PathBuf {
    unique_path(dir, ".tailwindcss.download")
}

/// The SHA-256 of the file at `path`, in lower-case hex.
#[instrument(skip_all, fields(path = %path.display()))]
fn digest_of(path: &Path) -> Result<String> {
    let bytes = read(path).map_err(|e| BuildError::tailwind_io(path, e))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

/// Marks the file at `path` executable by everyone and writable by its owner.
#[cfg(unix)]
#[instrument(skip_all, fields(path = %path.display()))]
fn make_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    set_permissions(path, Permissions::from_mode(0o755))
        .map_err(|e| BuildError::tailwind_io(path, e))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;
    use std::fmt::Debug;
    use std::fs::read_dir;
    use std::io::Error as IoError;

    use fundamental_core::Error as _;
    use tracing_test::traced_test;

    #[test]
    fn each_supported_platform_has_its_pinned_digest() {
        for (os, arch, expected) in [
            ("linux", "x86_64", "linux-x64"),
            ("linux", "aarch64", "linux-arm64"),
            ("macos", "x86_64", "macos-x64"),
            ("macos", "aarch64", "macos-arm64"),
        ] {
            let platform = platform(os, arch).unwrap();
            assert_eq!(platform, expected);
            assert_eq!(digest_for(&platform).unwrap().len(), 64);
        }
        assert!(platform("windows", "x86_64").is_err());
        assert!(platform("linux", "riscv64").is_err());
    }

    #[test]
    fn each_fetch_downloads_into_its_own_file() {
        let dir = Path::new("/cache/tailwindcss/4.1.11");
        let first = partial_in(dir);
        let second = partial_in(dir);
        assert_eq!(first.parent(), Some(dir));
        assert!(
            first
                .to_string_lossy()
                .contains(&format!(".tailwindcss.download-{}-", id())),
            "two processes fetching at once never write the same file: {}",
            first.display()
        );
        assert_ne!(
            first, second,
            "two fetches in one process never write the same file"
        );
    }

    #[test]
    fn a_binary_is_known_only_by_its_sha256() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tailwindcss");
        write(&file, b"abc").unwrap();
        assert_eq!(
            digest_of(&file).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_ne!(digest_of(&file).unwrap(), digest_for("linux-x64").unwrap());
    }

    fn tailwind_in(dir: &Path, bytes: &[u8]) -> PathBuf {
        let file = dir.join("tailwindcss");
        write(&file, bytes).unwrap();
        file
    }

    #[test]
    fn an_installed_binary_with_the_pinned_digest_is_used_without_a_download() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let wrong = tempfile::tempdir().unwrap();
        tailwind_in(wrong.path(), b"other");
        let right = tempfile::tempdir().unwrap();
        tailwind_in(right.path(), b"abc");
        let empty = tempfile::tempdir().unwrap();
        let path = std::env::join_paths([empty.path(), wrong.path(), right.path()]).unwrap();

        // On PATH: the first tailwindcss whose digest is the pinned one.
        assert_eq!(
            installed_dir(None, Some(&path), abc),
            Some(right.path().to_path_buf())
        );
        // TAILWINDCSS_BIN wins over PATH when its digest matches.
        let named = tempfile::tempdir().unwrap();
        let bin = tailwind_in(named.path(), b"abc");
        assert_eq!(
            installed_dir(Some(bin.as_os_str()), Some(&path), abc),
            Some(named.path().to_path_buf())
        );
        // A TAILWINDCSS_BIN with another digest is passed over for PATH.
        let other = tailwind_in(wrong.path(), b"other");
        assert_eq!(
            installed_dir(Some(other.as_os_str()), Some(&path), abc),
            Some(right.path().to_path_buf())
        );
        // Nothing matching: the caller falls back to the download.
        let only_wrong = std::env::join_paths([wrong.path()]).unwrap();
        assert_eq!(installed_dir(None, Some(&only_wrong), abc), None);
        assert_eq!(installed_dir(None, None, abc), None);
    }

    /// A stand-in `tailwindcss` that writes the `TMPDIR` it was given to its `--output`, then
    /// exits with `code`.
    #[cfg(unix)]
    fn reporting_tmpdir(dir: &Path, code: u8) -> PathBuf {
        let binary = tailwind_in(
            dir,
            format!("#!/bin/sh\nprintf '%s' \"$TMPDIR\" > \"$4\"\nexit {code}\n").as_bytes(),
        );
        make_executable(&binary).unwrap();
        binary
    }

    /// A run of `binary` that succeeds, the `TMPDIR` it reported read back from its output.
    #[cfg(unix)]
    fn reported_tmpdir(dir: &Path, binary: &Path, name: &str) -> String {
        let input = dir.join("input.css");
        write(&input, "").unwrap();
        let output = dir.join(name);
        run(binary, &input, &output, &temp_dir()).unwrap();
        read_to_string(output).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn no_two_runs_share_a_temp_directory() {
        let dir = tempfile::tempdir().unwrap();
        let binary = reporting_tmpdir(dir.path(), 0);

        let first = reported_tmpdir(dir.path(), &binary, "first");
        let second = reported_tmpdir(dir.path(), &binary, "second");

        assert!(!first.is_empty(), "the process is given a TMPDIR");
        assert_ne!(Path::new(&first), temp_dir());
        assert_ne!(first, second);
    }

    #[cfg(unix)]
    #[test]
    fn a_run_removes_its_temp_directory_afterwards() {
        let dir = tempfile::tempdir().unwrap();
        let binary = reporting_tmpdir(dir.path(), 0);

        let temp = reported_tmpdir(dir.path(), &binary, "output");

        assert!(!temp.is_empty(), "the process is given a TMPDIR");
        assert!(
            !Path::new(&temp).exists(),
            "{temp} is removed after the run"
        );
    }

    #[cfg(unix)]
    #[traced_test]
    #[test]
    fn a_runs_span_carries_its_temp_directory() {
        let dir = tempfile::tempdir().unwrap();
        let binary = reporting_tmpdir(dir.path(), 0);

        let temp = reported_tmpdir(dir.path(), &binary, "output");

        assert!(logs_contain(&format!("temp_dir={temp}")));
    }

    #[cfg(unix)]
    #[test]
    fn a_refused_run_still_removes_its_temp_directory() {
        let dir = tempfile::tempdir().unwrap();
        let binary = reporting_tmpdir(dir.path(), 1);
        let input = dir.path().join("input.css");
        write(&input, "").unwrap();
        let output = dir.path().join("output");

        let refused = run(&binary, &input, &output, &temp_dir());

        assert!(
            matches!(refused, Err(BuildError::Tailwind { .. })),
            "{refused:?}"
        );
        let temp = read_to_string(output).unwrap();
        assert!(!temp.is_empty());
        assert!(
            !Path::new(&temp).exists(),
            "{temp} is removed after a refusal"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_run_whose_temp_directory_cannot_be_made_fails_without_running() {
        let dir = tempfile::tempdir().unwrap();
        let binary = reporting_tmpdir(dir.path(), 0);
        let input = dir.path().join("input.css");
        write(&input, "").unwrap();
        let output = dir.path().join("output");
        let not_a_directory = dir.path().join("plain-file");
        write(&not_a_directory, "").unwrap();

        let failed = run(&binary, &input, &output, &not_a_directory);

        let Err(BuildError::TailwindIo { path, .. }) = failed else {
            panic!("expected BuildError::TailwindIo, got {failed:?}");
        };
        assert!(path.starts_with(&not_a_directory), "{}", path.display());
        assert!(!output.exists(), "tailwindcss is not started");
    }

    /// Runs `run` on a binary that does not exist, returning that binary's path and the error.
    fn run_missing_binary() -> (PathBuf, BuildError) {
        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("no-such-tailwindcss");
        let input = dir.path().join("input.css");
        write(&input, "").unwrap();
        let failed = run(&binary, &input, &dir.path().join("output"), &temp_dir());
        (binary, failed.unwrap_err())
    }

    #[test]
    fn a_binary_that_cannot_be_started_is_a_tailwind_spawn_error_with_its_code() {
        let (_, error) = run_missing_binary();

        assert!(
            matches!(error, BuildError::TailwindSpawn { .. }),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "BUILD_042");
        assert_eq!(error.http_status_code(), 500);
    }

    #[test]
    fn a_binary_that_cannot_be_started_names_its_program_and_keeps_its_io_error() {
        let (binary, error) = run_missing_binary();

        let BuildError::TailwindSpawn { program, source } = error else {
            panic!("expected BuildError::TailwindSpawn, got {error:?}");
        };
        assert_eq!(program, binary);
        assert_eq!(source.kind(), ErrorKind::NotFound);
    }

    #[cfg(unix)]
    #[traced_test]
    #[test]
    fn a_temp_directory_left_behind_is_warned_about() {
        let dir = tempfile::tempdir().unwrap();
        let binary = tailwind_in(dir.path(), b"#!/bin/sh\nrm -rf \"$TMPDIR\"\n");
        make_executable(&binary).unwrap();
        let input = dir.path().join("input.css");
        write(&input, "").unwrap();

        run(&binary, &input, &dir.path().join("output"), &temp_dir()).unwrap();

        assert!(logs_contain("WARN"));
        assert!(logs_contain("the scratch directory was left behind"));
    }

    #[test]
    fn a_refused_utilities_compile_leaves_no_scratch_directory() {
        let root = tempfile::tempdir().unwrap();

        let refused = utilities_in(root.path(), &[Path::new("src")], |input, _| {
            Err(BuildError::tailwind(
                input.display().to_string(),
                "tailwindcss refused it",
            ))
        });

        let Err(error @ BuildError::Tailwind { .. }) = refused else {
            panic!("expected BuildError::Tailwind, got {refused:?}");
        };
        assert_eq!(error.error_code(), "BUILD_038");
        assert_eq!(error.http_status_code(), 500);
        assert_eq!(
            read_dir(root.path()).unwrap().count(),
            0,
            "the scratch directory is removed after a refusal"
        );
    }

    #[test]
    fn utilities_reads_back_the_compiled_stylesheet_and_removes_its_scratch_directory() {
        let root = tempfile::tempdir().unwrap();

        let css = utilities_in(root.path(), &[Path::new("src")], |input, output| {
            let written = read_to_string(input).unwrap();
            assert!(written.contains("@source \"src\";"), "{written}");
            write(output, ".p-4{padding:1rem}").unwrap();
            Ok(())
        });

        assert_eq!(css.unwrap(), ".p-4{padding:1rem}");
        assert_eq!(read_dir(root.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_scratch_directory_exists_while_held_and_is_gone_once_dropped() {
        let root = tempfile::tempdir().unwrap();

        let scratch = ScratchDir::create(root.path(), "fundamental-tailwind").unwrap();
        let path = scratch.path().to_path_buf();
        assert!(path.is_dir(), "{} exists while held", path.display());
        assert_eq!(path.parent(), Some(root.path()));
        drop(scratch);

        assert!(!path.exists(), "{} is removed on drop", path.display());
    }

    /// The path of a [`BuildError::TailwindIo`], once its code, status and `io::Error` cause are
    /// the contract's.
    fn assert_tailwind_io(failed: Result<impl Debug>) -> (PathBuf, ErrorKind) {
        let Err(error @ BuildError::TailwindIo { .. }) = failed else {
            panic!("expected BuildError::TailwindIo, got {failed:?}");
        };
        assert_eq!(error.error_code(), "BUILD_041");
        assert_eq!(error.http_status_code(), 500);
        let kind = error
            .source()
            .and_then(|source| source.downcast_ref::<IoError>())
            .map(IoError::kind);
        let Some(kind) = kind else {
            panic!("the source is the io::Error: {error:?}");
        };
        let BuildError::TailwindIo { path, .. } = error else {
            unreachable!("matched as BuildError::TailwindIo above");
        };
        (path, kind)
    }

    #[test]
    fn a_scratch_directory_that_cannot_be_made_is_a_tailwind_io_error() {
        let root = tempfile::tempdir().unwrap();
        let not_a_directory = root.path().join("plain-file");
        write(&not_a_directory, "").unwrap();

        let failed = ScratchDir::create(&not_a_directory, "fundamental-tailwind");

        let (path, _) = assert_tailwind_io(failed.map(|scratch| scratch.path().to_path_buf()));
        assert!(path.starts_with(&not_a_directory), "{}", path.display());
    }

    #[test]
    fn a_stylesheet_that_cannot_be_read_back_is_a_tailwind_io_error() {
        let root = tempfile::tempdir().unwrap();
        let mut expected = None;

        let failed = utilities_in(root.path(), &[Path::new("src")], |_, output| {
            expected = Some(output.to_path_buf());
            Ok(())
        });

        let (path, kind) = assert_tailwind_io(failed);
        assert_eq!(kind, ErrorKind::NotFound);
        assert_eq!(Some(path), expected);
    }

    #[test]
    fn a_failed_read_back_still_removes_the_scratch_directory() {
        let root = tempfile::tempdir().unwrap();

        let failed = utilities_in(root.path(), &[Path::new("src")], |_, _| Ok(()));

        assert!(failed.is_err(), "{failed:?}");
        assert_eq!(
            read_dir(root.path()).unwrap().count(),
            0,
            "the scratch directory is removed after a failed read-back"
        );
    }

    #[traced_test]
    #[test]
    fn a_scratch_directorys_span_carries_its_root_prefix_and_path() {
        let root = tempfile::tempdir().unwrap();

        let scratch = ScratchDir::create(root.path(), "fundamental-tailwind").unwrap();

        assert!(logs_contain(&format!("root={}", root.path().display())));
        assert!(logs_contain("prefix=fundamental-tailwind"));
        assert!(logs_contain(&format!("dir={}", scratch.path().display())));
    }

    #[traced_test]
    #[test]
    fn a_utilities_span_carries_its_sources_and_scratch_directory() {
        let root = tempfile::tempdir().unwrap();
        let mut scratch = None;

        utilities_in(
            root.path(),
            &[Path::new("src"), Path::new("pages")],
            |input, output| {
                scratch = input.parent().map(Path::to_path_buf);
                write(output, "").unwrap();
                Ok(())
            },
        )
        .unwrap();

        let scratch = scratch.unwrap();
        assert!(logs_contain("utilities_in"));
        assert!(logs_contain("sources=2"));
        assert!(logs_contain(&format!("dir={}", scratch.display())));
    }

    #[traced_test]
    #[test]
    fn a_scratch_directory_left_behind_is_warned_about_with_its_path_and_error() {
        let root = tempfile::tempdir().unwrap();
        let scratch = ScratchDir::create(root.path(), "fundamental-tailwind").unwrap();
        let path = scratch.path().to_path_buf();
        remove_dir_all(&path).unwrap();
        let error = remove_dir_all(&path).unwrap_err();

        drop(scratch);

        assert!(logs_contain("WARN"));
        assert!(logs_contain("the scratch directory was left behind"));
        assert!(logs_contain(&format!("dir={}", path.display())));
        assert!(logs_contain(&format!("error={error}")));
    }

    #[traced_test]
    #[test]
    fn a_partial_download_that_cannot_be_removed_is_warned_about_with_its_path_and_error() {
        let dir = tempfile::tempdir().unwrap();
        let partial = partial_in(dir.path());
        create_dir_all(&partial).unwrap();
        let error = remove_file(&partial).unwrap_err();

        drop(PartialDownload::new(partial.clone()));

        assert!(logs_contain("WARN"));
        assert!(logs_contain("the partial download was left behind"));
        assert!(logs_contain(&format!("path={}", partial.display())));
        assert!(logs_contain(&format!("error={error}")));
    }

    #[traced_test]
    #[test]
    fn a_partial_download_is_removed_on_drop_without_a_warning() {
        let dir = tempfile::tempdir().unwrap();
        let partial = partial_in(dir.path());
        write(&partial, b"half").unwrap();

        drop(PartialDownload::new(partial.clone()));

        assert!(!partial.exists(), "{} is removed", partial.display());
        assert!(!logs_contain("WARN"));
    }

    #[traced_test]
    #[test]
    fn a_partial_download_curl_never_wrote_is_not_warned_about() {
        let dir = tempfile::tempdir().unwrap();

        drop(PartialDownload::new(partial_in(dir.path())));

        assert!(!logs_contain("WARN"));
        assert!(logs_contain("no partial download to remove"));
    }

    #[traced_test]
    #[test]
    fn a_handed_over_download_is_not_removed() {
        let dir = tempfile::tempdir().unwrap();
        let partial = partial_in(dir.path());
        write(&partial, b"whole").unwrap();
        let binary = dir.path().join("tailwindcss");

        PartialDownload::new(partial.clone())
            .install(&binary)
            .unwrap();

        assert!(!partial.exists());
        assert_eq!(read(&binary).unwrap(), b"whole");
        assert!(!logs_contain("partial download removed"));
        assert!(!logs_contain("no partial download to remove"));
    }

    fn left_in(dir: &Path) -> Vec<String> {
        read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".tailwindcss.download"))
            .collect()
    }

    #[test]
    fn a_download_with_the_wrong_digest_is_refused_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let partial = partial_in(dir.path());
        write(&partial, b"tampered").unwrap();

        let error = verify_and_install(
            PartialDownload::new(partial),
            "https://example.invalid/tailwindcss",
            "0000",
            dir.path(),
        )
        .unwrap_err();

        assert!(matches!(error, BuildError::Tailwind { .. }), "{error:?}");
        assert!(left_in(dir.path()).is_empty());
        assert!(!dir.path().join("tailwindcss").exists());
    }

    #[test]
    fn a_verified_download_is_installed_executable() {
        let dir = tempfile::tempdir().unwrap();
        let partial = partial_in(dir.path());
        write(&partial, b"whole").unwrap();
        let digest = format!("{:x}", Sha256::digest(b"whole"));

        verify_and_install(
            PartialDownload::new(partial),
            "https://example.invalid/tailwindcss",
            &digest,
            dir.path(),
        )
        .unwrap();

        assert_eq!(read(dir.path().join("tailwindcss")).unwrap(), b"whole");
        assert!(left_in(dir.path()).is_empty());
    }

    #[test]
    fn a_failed_install_leaves_no_download_in_the_cache_directory() {
        let dir = tempfile::tempdir().unwrap();
        let partial = partial_in(dir.path());
        write(&partial, b"whole").unwrap();
        let binary = dir.path().join("tailwindcss");
        create_dir_all(binary.join("occupied")).unwrap();

        let error = PartialDownload::new(partial.clone())
            .install(&binary)
            .unwrap_err();

        assert!(matches!(error, BuildError::TailwindIo { .. }), "{error:?}");
        let left: Vec<_> = read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".tailwindcss.download"))
            .collect();
        assert!(left.is_empty(), "left behind: {left:?}");
    }

    /// Fetches the real release once; run with `--run-ignored only` where the network is up.
    #[test]
    #[ignore = "downloads the Tailwind release"]
    fn the_pinned_release_is_fetched_and_verified() {
        let dir = tempfile::tempdir().unwrap();
        let platform = platform(std::env::consts::OS, std::env::consts::ARCH).unwrap();
        let digest = digest_for(&platform).unwrap();
        fetch(&platform, digest, dir.path()).unwrap();
        let binary = dir.path().join("tailwindcss");
        assert_eq!(digest_of(&binary).unwrap(), digest);
        let version = Command::new(&binary).arg("--help").output().unwrap();
        assert!(String::from_utf8_lossy(&version.stdout).contains(VERSION));
    }
}
