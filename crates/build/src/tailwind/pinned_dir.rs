//! [`pinned_dir`] — where the pinned `tailwindcss` is: an installed one, the cached one, or a
//! fresh download, each checked against the release's published digest.

use std::env::consts::{ARCH, OS};
use std::env::{split_paths, var_os};
use std::ffi::OsStr;
use std::fs::{Permissions, create_dir_all, read, remove_file, rename, set_permissions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};
use tracing::{debug, instrument, trace, warn};

use super::run::unique_path;
use crate::BuildError;

type Result<T> = std::result::Result<T, BuildError>;

/// The Tailwind release every project's stylesheet is built with.
pub const VERSION: &str = "4.1.11";

/// The name every fetch's own download file starts with, ahead of what makes it unique.
const DOWNLOAD_PREFIX: &str = ".tailwindcss.download";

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
#[instrument(fields(version = VERSION))]
#[expect(
    clippy::cognitive_complexity,
    reason = "straight-line; the span's and each tracing event's expansions are counted"
)]
pub fn pinned_dir() -> Result<PathBuf> {
    let platform = platform(OS, ARCH)?;
    let digest = digest_for(&platform)?;
    let env_bin = var_os("TAILWINDCSS_BIN");
    let path = var_os("PATH");
    if let Some(dir) = installed_dir(env_bin.as_deref(), path.as_deref(), digest) {
        debug!(dir = %dir.display(), "using the installed tailwindcss");
        return Ok(dir);
    }
    let xdg_cache_home = var_os("XDG_CACHE_HOME");
    let home = var_os("HOME");
    let dir = cache_root(xdg_cache_home.as_deref(), home.as_deref())?
        .join("tailwindcss")
        .join(VERSION);
    if cache_holds_pinned(&dir, digest)? {
        return Ok(dir);
    }
    fetch(&platform, digest, &dir)?;
    debug!(dir = %dir.display(), "using the fetched tailwindcss");
    Ok(dir)
}

/// Whether `dir` holds a cached `tailwindcss` whose SHA-256 is `digest`. A miss is logged with
/// the cached binary's digest, or `none` when nothing is cached, and the pinned one.
///
/// # Errors
/// [`BuildError::TailwindIo`] when the cached binary cannot be read.
#[instrument(skip_all, fields(dir = %dir.display()))]
#[expect(
    clippy::cognitive_complexity,
    reason = "one branch; the span's and each tracing event's expansions are counted"
)]
fn cache_holds_pinned(dir: &Path, digest: &str) -> Result<bool> {
    let binary = dir.join("tailwindcss");
    let cached = if binary.is_file() {
        Some(digest_of(&binary)?)
    } else {
        None
    };
    if cached.as_deref() == Some(digest) {
        debug!(dir = %dir.display(), "using the cached tailwindcss");
        return Ok(true);
    }
    debug!(
        dir = %dir.display(),
        cached = %cached.as_deref().unwrap_or("none"),
        pinned = %digest,
        "no installed or cached tailwindcss with the pinned digest; fetching it"
    );
    Ok(false)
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

/// The directory of an installed `tailwindcss` whose SHA-256 is `digest`: `env_bin` first, then
/// each `PATH` entry; `env_bin` counts only when it is a file named `tailwindcss`. Each candidate
/// passed over is logged with its path and the reason.
#[instrument(skip_all, fields(env_bin = ?env_bin))]
fn installed_dir(env_bin: Option<&OsStr>, path: Option<&OsStr>, digest: &str) -> Option<PathBuf> {
    let named = env_bin.map(PathBuf::from).and_then(|bin| named_dir(&bin));
    named
        .into_iter()
        .chain(
            path.map(|p| split_paths(p).collect::<Vec<_>>())
                .unwrap_or_default(),
        )
        .find(|dir| matches_digest(&dir.join("tailwindcss"), digest))
}

/// The directory of the `TAILWINDCSS_BIN` at `bin` when it is a file named `tailwindcss`;
/// otherwise it is passed over, logged with its path and the reason.
#[expect(
    clippy::cognitive_complexity,
    reason = "two checks; each tracing event's expansion is counted"
)]
fn named_dir(bin: &Path) -> Option<PathBuf> {
    if bin.file_name().is_none_or(|name| name != "tailwindcss") {
        debug!(
            bin = %bin.display(),
            "TAILWINDCSS_BIN passed over: its file is not named tailwindcss"
        );
        return None;
    }
    if !bin.is_file() {
        debug!(
            bin = %bin.display(),
            exists = bin.exists(),
            "TAILWINDCSS_BIN passed over: it is not a file"
        );
        return None;
    }
    bin.parent().map(Path::to_path_buf)
}

/// Whether `binary` is a file whose SHA-256 is `digest`. A file that is there but is not the
/// pinned binary is logged with its path and the reason; a directory without one is traced.
#[expect(
    clippy::cognitive_complexity,
    reason = "one match; each tracing event's expansion is counted"
)]
fn matches_digest(binary: &Path, digest: &str) -> bool {
    if !binary.is_file() {
        trace!(binary = %binary.display(), "no tailwindcss file here");
        return false;
    }
    match digest_of(binary) {
        Ok(found) if found == digest => true,
        Ok(found) => {
            debug!(
                binary = %binary.display(),
                %found,
                pinned = %digest,
                "installed tailwindcss passed over: its SHA-256 is not the pinned one"
            );
            false
        }
        Err(error) => {
            debug!(
                binary = %binary.display(),
                %error,
                "installed tailwindcss passed over: it could not be read"
            );
            false
        }
    }
}

#[instrument]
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

#[instrument]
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

/// Fundamental's cache directory: under `XDG_CACHE_HOME` when it is set, otherwise under
/// `HOME`'s `.cache`.
///
/// The span says which variables are set, not their paths: `HOME` names the user.
#[instrument(
    skip_all,
    fields(xdg_cache_home_set = xdg_cache_home.is_some(), home_set = home.is_some())
)]
fn cache_root(xdg_cache_home: Option<&OsStr>, home: Option<&OsStr>) -> Result<PathBuf> {
    xdg_cache_home
        .map(PathBuf::from)
        .or_else(|| home.map(|home| PathBuf::from(home).join(".cache")))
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
    unique_path(dir, DOWNLOAD_PREFIX)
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
    use std::env::join_paths;
    use std::fmt;
    use std::fs::{read_dir, write};
    use std::mem::take;
    use std::process::id;
    use std::sync::{Arc, Mutex};

    use tracing::field::{Field, Visit};
    use tracing::span::{Attributes, Id};
    use tracing::subscriber::with_default;
    use tracing::{Event, Level, Subscriber};
    use tracing_subscriber::Layer;
    use tracing_subscriber::layer::{Context, SubscriberExt as _};
    use tracing_subscriber::registry::Registry;
    use tracing_test::traced_test;

    /// What `work` recorded: each span opened, by name with its fields as text, and the level of
    /// each event.
    #[derive(Default)]
    struct Recorded {
        spans: Vec<(&'static str, Vec<(String, String)>)>,
        events: Vec<Level>,
    }

    impl Recorded {
        /// The fields of the one span named `name`.
        #[track_caller]
        fn span(&self, name: &str) -> &[(String, String)] {
            let named: Vec<_> = self.spans.iter().filter(|(n, _)| *n == name).collect();
            assert_eq!(named.len(), 1, "one span `{name}`, got {:?}", self.spans);
            &named[0].1
        }
    }

    struct Recorder(Arc<Mutex<Recorded>>);

    impl<S: Subscriber> Layer<S> for Recorder {
        fn on_new_span(&self, attrs: &Attributes<'_>, _id: &Id, _ctx: Context<'_, S>) {
            let mut fields = Fields(Vec::new());
            attrs.record(&mut fields);
            self.0
                .lock()
                .unwrap()
                .spans
                .push((attrs.metadata().name(), fields.0));
        }

        fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
            self.0
                .lock()
                .unwrap()
                .events
                .push(*event.metadata().level());
        }
    }

    struct Fields(Vec<(String, String)>);

    impl Visit for Fields {
        fn record_str(&mut self, field: &Field, value: &str) {
            self.0.push((field.name().to_owned(), value.to_owned()));
        }

        fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
            self.0.push((field.name().to_owned(), format!("{value:?}")));
        }
    }

    /// Runs `work` under a subscriber that records every span and event.
    fn recording<T>(work: impl FnOnce() -> T) -> (T, Recorded) {
        let recorded = Arc::new(Mutex::new(Recorded::default()));
        let subscriber = Registry::default().with(Recorder(Arc::clone(&recorded)));
        let out = with_default(subscriber, work);
        let recorded = take(&mut *recorded.lock().unwrap());
        (out, recorded)
    }

    fn pairs(fields: &[(&str, &str)]) -> Vec<(String, String)> {
        fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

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
    fn an_unsupported_platform_opens_its_span_and_logs_nothing() {
        let (result, recorded) = recording(|| platform("windows", "x86_64"));

        assert!(result.is_err());
        assert_eq!(
            recorded.span("platform"),
            pairs(&[("os", "windows"), ("arch", "x86_64")])
        );
        assert!(
            recorded.events.is_empty(),
            "the build logs the error where it handles it: {:?}",
            recorded.events
        );
    }

    #[test]
    fn a_platform_without_a_pinned_digest_opens_its_span_and_logs_nothing() {
        let (result, recorded) = recording(|| digest_for("windows-x64"));

        assert!(result.is_err());
        assert_eq!(
            recorded.span("digest_for"),
            pairs(&[("platform", "windows-x64")])
        );
        assert!(
            recorded.events.is_empty(),
            "the build logs the error where it handles it: {:?}",
            recorded.events
        );
    }

    #[test]
    fn no_cache_directory_opens_its_span_and_logs_nothing() {
        let (result, recorded) = recording(|| cache_root(None, None));

        assert!(result.is_err());
        assert_eq!(
            recorded.span("cache_root"),
            pairs(&[("xdg_cache_home_set", "false"), ("home_set", "false")]),
            "the span says which variables are set, never their paths"
        );
        assert!(
            recorded.events.is_empty(),
            "the build logs the error where it handles it: {:?}",
            recorded.events
        );
    }

    #[test]
    fn the_cache_root_span_says_which_variables_are_set_without_their_paths() {
        let (result, recorded) = recording(|| cache_root(None, Some(OsStr::new("/home/someone"))));

        assert!(result.is_ok());
        assert_eq!(
            recorded.span("cache_root"),
            pairs(&[("xdg_cache_home_set", "false"), ("home_set", "true")])
        );
    }

    #[test]
    fn the_cache_directory_is_under_xdg_cache_home_otherwise_home() {
        let xdg = OsStr::new("/xdg");
        let home = OsStr::new("/home/someone");

        assert_eq!(
            cache_root(Some(xdg), Some(home)).unwrap(),
            Path::new("/xdg/fundamental")
        );
        assert_eq!(
            cache_root(None, Some(home)).unwrap(),
            Path::new("/home/someone/.cache/fundamental")
        );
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
                .contains(&format!("{DOWNLOAD_PREFIX}-{}-", id())),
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
        let path = join_paths([empty.path(), wrong.path(), right.path()]).unwrap();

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
        let only_wrong = join_paths([wrong.path()]).unwrap();
        assert_eq!(installed_dir(None, Some(&only_wrong), abc), None);
        assert_eq!(installed_dir(None, None, abc), None);
    }

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[traced_test]
    #[test]
    fn an_installed_binary_with_another_digest_is_logged_with_both_digests() {
        let wrong = tempfile::tempdir().unwrap();
        let other = tailwind_in(wrong.path(), b"other");
        let found = format!("{:x}", Sha256::digest(b"other"));

        assert_eq!(installed_dir(Some(other.as_os_str()), None, ABC), None);

        assert!(logs_contain(
            "installed tailwindcss passed over: its SHA-256 is not the pinned one"
        ));
        assert!(logs_contain(&format!("binary={}", other.display())));
        assert!(logs_contain(&format!("found={found}")));
        assert!(logs_contain(&format!("pinned={ABC}")));
    }

    #[traced_test]
    #[test]
    fn a_tailwindcss_bin_not_named_tailwindcss_is_logged_with_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let misnamed = dir.path().join("tailwind");
        write(&misnamed, b"abc").unwrap();

        assert_eq!(installed_dir(Some(misnamed.as_os_str()), None, ABC), None);

        assert!(logs_contain(
            "TAILWINDCSS_BIN passed over: its file is not named tailwindcss"
        ));
        assert!(logs_contain(&format!("bin={}", misnamed.display())));
    }

    #[traced_test]
    #[test]
    fn a_missing_tailwindcss_bin_is_logged_with_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("tailwindcss");

        assert_eq!(installed_dir(Some(missing.as_os_str()), None, ABC), None);

        assert!(logs_contain(
            "TAILWINDCSS_BIN passed over: it is not a file"
        ));
        assert!(logs_contain(&format!("bin={}", missing.display())));
        assert!(logs_contain("exists=false"));
    }

    #[traced_test]
    #[test]
    fn a_tailwindcss_bin_that_is_a_directory_is_logged_with_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let directory = dir.path().join("tailwindcss");
        create_dir_all(&directory).unwrap();

        assert_eq!(installed_dir(Some(directory.as_os_str()), None, ABC), None);

        assert!(logs_contain(
            "TAILWINDCSS_BIN passed over: it is not a file"
        ));
        assert!(logs_contain(&format!("bin={}", directory.display())));
        assert!(logs_contain("exists=true"));
    }

    #[cfg(unix)]
    #[traced_test]
    #[test]
    fn an_installed_binary_that_cannot_be_read_is_logged_with_its_path_and_error() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let unreadable = tailwind_in(dir.path(), b"abc");
        set_permissions(&unreadable, Permissions::from_mode(0o000)).unwrap();
        let error = digest_of(&unreadable).unwrap_err();

        assert_eq!(installed_dir(Some(unreadable.as_os_str()), None, ABC), None);

        assert!(logs_contain(
            "installed tailwindcss passed over: it could not be read"
        ));
        assert!(logs_contain(&format!("binary={}", unreadable.display())));
        assert!(logs_contain(&format!("error={error}")));
    }

    #[traced_test]
    #[test]
    fn a_cached_binary_with_another_digest_is_a_miss_logged_with_both_digests() {
        let dir = tempfile::tempdir().unwrap();
        tailwind_in(dir.path(), b"other");
        let found = format!("{:x}", Sha256::digest(b"other"));

        assert!(!cache_holds_pinned(dir.path(), ABC).unwrap());

        assert!(logs_contain(
            "no installed or cached tailwindcss with the pinned digest; fetching it"
        ));
        assert!(logs_contain(&format!("cached={found}")));
        assert!(logs_contain(&format!("pinned={ABC}")));
    }

    #[traced_test]
    #[test]
    fn an_empty_cache_is_a_miss_logged_as_nothing_cached() {
        let dir = tempfile::tempdir().unwrap();

        assert!(!cache_holds_pinned(dir.path(), ABC).unwrap());

        assert!(logs_contain("cached=none"));
        assert!(logs_contain(&format!("pinned={ABC}")));
    }

    #[traced_test]
    #[test]
    fn a_cached_binary_with_the_pinned_digest_is_used() {
        let dir = tempfile::tempdir().unwrap();
        tailwind_in(dir.path(), b"abc");

        assert!(cache_holds_pinned(dir.path(), ABC).unwrap());

        assert!(logs_contain("using the cached tailwindcss"));
        assert!(!logs_contain("fetching it"));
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
            .filter(|name| name.starts_with(DOWNLOAD_PREFIX))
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
        let left = left_in(dir.path());
        assert!(left.is_empty(), "left behind: {left:?}");
    }

    /// Fetches the real release once; run with `--run-ignored only` where the network is up.
    #[test]
    #[ignore = "downloads the Tailwind release"]
    fn the_pinned_release_is_fetched_and_verified() {
        let dir = tempfile::tempdir().unwrap();
        let platform = platform(OS, ARCH).unwrap();
        let digest = digest_for(&platform).unwrap();
        fetch(&platform, digest, dir.path()).unwrap();
        let binary = dir.path().join("tailwindcss");
        assert_eq!(digest_of(&binary).unwrap(), digest);
        let version = Command::new(&binary).arg("--help").output().unwrap();
        assert!(String::from_utf8_lossy(&version.stdout).contains(VERSION));
    }
}
