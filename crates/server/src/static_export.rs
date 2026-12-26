//! [`StaticExport`], a router's pages and files written as a folder any static host serves.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tracing::{debug, info, instrument};

use crate::{
    Method, NAVIGATE_HEADER, RequestHeaders, Router, ServerRequest, StaticExportError,
    StaticExportReport,
};

/// Writes what a router serves into a folder: every page as `<address>/index.html`, and every
/// stylesheet, script, image and document at its own path.
///
/// Each page is rendered through the router itself, in process and with no socket, as a
/// [navigation render](crate::NAVIGATE_HEADER): the whole document, in order, every resource
/// resolved in place. Nothing is removed from the folder first, so export into an empty one.
///
/// ```
/// # extern crate fundamental_server;
/// # extern crate fundamental_core;
/// # extern crate tokio;
/// # extern crate tempfile;
/// use fundamental_core::AnyError;
/// use fundamental_server::{HttpContext, Route, Router, StaticExport};
///
/// # tokio::runtime::Builder::new_current_thread().build().expect("a runtime").block_on(async {
/// let router = Router::<()>::new().route(Route::html("/about", |_: HttpContext<()>| async {
///     Ok::<_, AnyError>("<h1>About</h1>".to_owned())
/// }))?;
/// let out = tempfile::tempdir().expect("a folder");
///
/// let report = StaticExport::to(out.path()).write(&router, &()).await?;
///
/// assert_eq!(report.pages, ["/about"]);
/// assert!(out.path().join("about/index.html").is_file());
/// # Ok::<(), AnyError>(())
/// # }).expect("the export is written");
/// ```
#[derive(Debug, Clone)]
#[must_use]
pub struct StaticExport {
    out: PathBuf,
}

impl StaticExport {
    /// An export into the folder `out`, created when it does not exist.
    pub fn to(out: impl Into<PathBuf>) -> Self {
        Self { out: out.into() }
    }

    /// The folder the export is written into.
    #[must_use]
    pub fn out_dir(&self) -> &Path {
        &self.out
    }

    /// Renders every page `router` serves at a fixed path over `state` and writes it, then every
    /// file the router holds or serves from disk.
    ///
    /// # Errors
    /// [`StaticExportError::PageRefused`] for a page that answers anything but `200`,
    /// [`StaticExportError::AddressUnwritable`] for an address that names no file inside the
    /// folder, and [`StaticExportError::Io`] for a file that cannot be written. What was written
    /// before the failure stays in the folder.
    #[instrument(name = "static_export", skip_all, fields(out = %self.out.display()))]
    pub async fn write<S>(
        &self,
        router: &Router<S>,
        state: &S,
    ) -> Result<StaticExportReport, StaticExportError>
    where
        S: Clone + Send + Sync + 'static,
    {
        let mut report = StaticExportReport::default();
        for address in router.page_paths() {
            let html = render(router, state, address).await?;
            self.write_file(&page_file(address)?, &html)?;
            debug!(address, bytes = html.len(), "wrote a page");
            report.pages.push(address.to_owned());
        }
        report.files = self.write_files(router)?;
        info!(
            pages = report.pages.len(),
            files = report.files,
            "the static export is written"
        );
        Ok(report)
    }

    /// Writes every file `router` holds in memory and copies every folder it serves from disk.
    fn write_files<S>(&self, router: &Router<S>) -> Result<usize, StaticExportError>
    where
        S: Send + Sync + 'static,
    {
        let mut written = 0;
        for (path, asset) in router.held_files() {
            self.write_file(&relative(path)?, asset.bytes())?;
            written += 1;
        }
        for (prefix, root) in router.disk_mounts() {
            written += copy_dir(root, &self.out.join(relative(prefix)?))?;
        }
        Ok(written)
    }

    /// Writes `bytes` at `file`, a path inside the folder, creating the folders above it.
    fn write_file(&self, file: &Path, bytes: &[u8]) -> Result<(), StaticExportError> {
        let path = self.out.join(file);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| failed(parent, source))?;
        }
        fs::write(&path, bytes).map_err(|source| failed(&path, source))
    }
}

/// The HTML `router` answers a navigation to `address` with.
async fn render<S>(
    router: &Router<S>,
    state: &S,
    address: &str,
) -> Result<Vec<u8>, StaticExportError>
where
    S: Clone + Send + Sync + 'static,
{
    let headers: RequestHeaders = [
        (NAVIGATE_HEADER.to_owned(), "1".to_owned()),
        ("accept".to_owned(), "text/html".to_owned()),
    ]
    .into_iter()
    .collect();
    let request = ServerRequest::new(Method::Get, address, state.clone()).with_headers(headers);
    let response = router.dispatch(request).await.buffered().await;
    match response.status() {
        200 => Ok(response.into_body()),
        status => Err(StaticExportError::PageRefused {
            address: address.to_owned(),
            status,
        }),
    }
}

/// The file a page at `address` is written as: `index.html` in the folder its address names.
fn page_file(address: &str) -> Result<PathBuf, StaticExportError> {
    Ok(relative(address)?.join("index.html"))
}

/// `address` as a path inside the output folder, each segment percent-decoded.
fn relative(address: &str) -> Result<PathBuf, StaticExportError> {
    let unwritable = || StaticExportError::AddressUnwritable {
        address: address.to_owned(),
    };
    let mut path = PathBuf::new();
    for segment in address.trim_matches('/').split('/') {
        if segment.is_empty() && path.as_os_str().is_empty() {
            // The root, or a mount at it.
            continue;
        }
        let name = decoded(segment).ok_or_else(unwritable)?;
        let outside =
            name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']);
        if outside {
            return Err(unwritable());
        }
        path.push(name);
    }
    Ok(path)
}

/// `segment` with every `%XX` decoded; `None` when an escape is malformed or the bytes are not UTF-8.
fn decoded(segment: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(segment.len());
    let mut rest = segment.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let high = char::from(rest.next()?).to_digit(16)?;
        let low = char::from(rest.next()?).to_digit(16)?;
        bytes.push(u8::try_from(high * 16 + low).ok()?);
    }
    String::from_utf8(bytes).ok()
}

/// Copies every file under `from` to the same place under `to`, and counts them.
fn copy_dir(from: &Path, to: &Path) -> Result<usize, StaticExportError> {
    fs::create_dir_all(to).map_err(|source| failed(to, source))?;
    let mut copied = 0;
    for entry in fs::read_dir(from).map_err(|source| failed(from, source))? {
        let entry = entry.map_err(|source| failed(from, source))?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if source.is_dir() {
            copied += copy_dir(&source, &target)?;
        } else {
            fs::copy(&source, &target).map_err(|error| failed(&source, error))?;
            copied += 1;
        }
    }
    Ok(copied)
}

fn failed(path: &Path, source: io::Error) -> StaticExportError {
    StaticExportError::Io {
        path: path.display().to_string(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::{AnyError, Error as _};
    use tempfile::TempDir;

    use super::*;
    use crate::{HttpContext, Route, ServerError, StaticAsset, StaticSource};

    fn page(path: &str, body: &'static str) -> Route<()> {
        Route::html(path, move |_: HttpContext<()>| async move {
            Ok::<_, AnyError>(body.to_owned())
        })
    }

    fn read(out: &TempDir, file: &str) -> String {
        fs::read_to_string(out.path().join(file)).expect("the file was written")
    }

    #[tokio::test]
    async fn every_fixed_page_is_written_as_the_index_of_its_address() {
        let router = Router::<()>::new()
            .route(page("/", "home"))
            .expect("unique route")
            .route(page("/about/team", "team"))
            .expect("unique route")
            .route(page("/users/{id}", "user"))
            .expect("unique route");
        let out = TempDir::new().expect("a folder");

        let report = StaticExport::to(out.path())
            .write(&router, &())
            .await
            .expect("the export is written");

        assert_eq!(report.pages, ["/", "/about/team"]);
        assert_eq!(read(&out, "index.html"), "home");
        assert_eq!(read(&out, "about/team/index.html"), "team");
    }

    #[tokio::test]
    async fn a_page_is_asked_for_as_a_navigation_render() {
        let router = Router::<()>::new()
            .route(Route::html("/", |ctx: HttpContext<()>| async move {
                Ok::<_, AnyError>(ctx.has_header(NAVIGATE_HEADER).to_string())
            }))
            .expect("unique route");
        let out = TempDir::new().expect("a folder");

        StaticExport::to(out.path())
            .write(&router, &())
            .await
            .expect("the export is written");

        assert_eq!(read(&out, "index.html"), "true");
    }

    #[tokio::test]
    async fn the_files_the_router_holds_are_written_at_their_paths() {
        let dist = TempDir::new().expect("a folder");
        fs::create_dir_all(dist.path().join("assets")).expect("a folder");
        fs::write(dist.path().join("app.css"), "body{}").expect("a file");
        fs::write(dist.path().join("assets/logo.svg"), "<svg/>").expect("a file");
        let router = Router::<()>::new()
            .route(page("/", "home"))
            .expect("unique route")
            .static_dir("/_fundamental", dist.path())
            .expect("the folder loads")
            .document(
                "/robots.txt",
                StaticAsset::typed(b"User-agent: *".to_vec(), "text/plain"),
            )
            .expect("a free path");
        let out = TempDir::new().expect("a folder");

        let report = StaticExport::to(out.path())
            .write(&router, &())
            .await
            .expect("the export is written");

        assert_eq!(report.files, 3);
        assert_eq!(read(&out, "_fundamental/app.css"), "body{}");
        assert_eq!(read(&out, "_fundamental/assets/logo.svg"), "<svg/>");
        assert_eq!(read(&out, "robots.txt"), "User-agent: *");
    }

    #[tokio::test]
    async fn a_folder_served_from_disk_is_copied_whole() {
        let dist = TempDir::new().expect("a folder");
        fs::create_dir_all(dist.path().join("fonts")).expect("a folder");
        fs::write(dist.path().join("fonts/inter.woff2"), "font").expect("a file");
        let router = Router::<()>::new()
            .static_dir_from("/_fundamental", dist.path(), StaticSource::Disk)
            .expect("the folder mounts");
        let out = TempDir::new().expect("a folder");

        let report = StaticExport::to(out.path())
            .write(&router, &())
            .await
            .expect("the export is written");

        assert_eq!(report.files, 1);
        assert_eq!(read(&out, "_fundamental/fonts/inter.woff2"), "font");
    }

    #[tokio::test]
    async fn a_page_that_refuses_fails_the_export_by_its_address() {
        let router = Router::<()>::new()
            .route(Route::html("/account", |_: HttpContext<()>| async {
                Err::<String, _>(AnyError::new(ServerError::unauthenticated()))
            }))
            .expect("unique route");
        let out = TempDir::new().expect("a folder");

        let refused = StaticExport::to(out.path())
            .write(&router, &())
            .await
            .expect_err("the page refuses");

        assert_eq!(refused.error_code(), "EXPORT_001");
        assert!(
            matches!(
                &refused,
                StaticExportError::PageRefused { address, status: 401 } if address == "/account"
            ),
            "{refused:?}"
        );
    }

    #[test]
    fn an_address_is_a_path_inside_the_folder() {
        assert_eq!(relative("/").expect("the root"), PathBuf::new());
        assert_eq!(
            relative("/a/b/").expect("inside"),
            PathBuf::from("a").join("b")
        );
        assert_eq!(
            relative("/caf%C3%A9").expect("inside"),
            PathBuf::from("café")
        );
    }

    #[test]
    fn an_address_that_leaves_the_folder_is_refused() {
        for address in ["/../etc", "/a/%2e%2e/b", "/a//b", "/a%2Fb", "/a/%zz"] {
            let refused = relative(address).expect_err("outside the folder");
            assert_eq!(refused.error_code(), "EXPORT_002", "{address}");
        }
    }
}
