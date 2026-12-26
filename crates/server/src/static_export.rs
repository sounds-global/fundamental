//! [`StaticExport`], a router's pages and files written as a folder any static host serves.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tracing::{debug, info, instrument};

use crate::rebase_css::rebase_css;
use crate::rebase_html::rebase_html;
use crate::route_pattern::RoutePattern;
use crate::{
    Method, NAVIGATE_HEADER, RequestHeaders, Route, Router, ServerRequest, StaticExportError,
    StaticExportReport, StaticParams,
};

/// Writes what a router serves into a folder: every page as `<address>/index.html`, and every
/// stylesheet, script, image and document at its own path.
///
/// Each page is rendered through the router itself, in process and with no socket, as a
/// [navigation render](crate::NAVIGATE_HEADER): the whole document, in order, every resource
/// resolved in place. Nothing is removed from the folder first, so export into an empty one.
///
/// Where the router resolves addresses against an
/// [`AddressSpace`](fundamental_core::address::AddressSpace), a page is written at its address
/// in every language the space serves, the unprefixed one in the space's default language. The
/// router's [`not_found`](Router::not_found) page is written as `404.html`, the file a static
/// host answers an unknown address with. A site served below the root of its host is exported
/// with a [`base_path`](Self::base_path).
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
    /// The path the site is served under, without a trailing slash; empty at the root.
    base: String,
}

impl StaticExport {
    /// An export into the folder `out`, created when it does not exist.
    pub fn to(out: impl Into<PathBuf>) -> Self {
        Self {
            out: out.into(),
            base: String::new(),
        }
    }

    /// Serves the site under `base`, as a project page is at `/docs`: every address a written
    /// page or stylesheet names from the root of the site gets `base` before it. The files
    /// stay where they were, so the folder is what the host mounts at `base`.
    ///
    /// A link, a file a page loads and where a form goes are rewritten (`href`, `src`,
    /// `srcset`, `action`, `poster`, the hydration bundle and its wasm), and each `url(...)` of
    /// a stylesheet. An address a script builds while it runs is not.
    ///
    /// ```
    /// # extern crate fundamental_server;
    /// use fundamental_server::StaticExport;
    ///
    /// let export = StaticExport::to("site").base_path("/docs/")?;
    /// assert_eq!(export.base(), "/docs");
    /// assert!(StaticExport::to("site").base_path("docs").is_err());
    /// # Ok::<(), fundamental_server::StaticExportError>(())
    /// ```
    ///
    /// # Errors
    /// [`StaticExportError::BasePathInvalid`] when `base` does not start with `/`, or holds an
    /// empty, `.` or `..` segment or a character outside letters, digits, `-`, `.`, `_` and `~`.
    pub fn base_path(mut self, base: &str) -> Result<Self, StaticExportError> {
        let trimmed = base.trim_end_matches('/');
        let segment_is_plain = |segment: &str| {
            !matches!(segment, "" | "." | "..")
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte))
        };
        let valid = trimmed.is_empty()
            || trimmed
                .strip_prefix('/')
                .is_some_and(|path| path.split('/').all(segment_is_plain));
        if !valid {
            return Err(StaticExportError::BasePathInvalid {
                base: base.to_owned(),
            });
        }
        trimmed.clone_into(&mut self.base);
        Ok(self)
    }

    /// The path the site is served under, without a trailing slash; empty at the root.
    #[must_use]
    pub fn base(&self) -> &str {
        &self.base
    }

    /// The folder the export is written into.
    #[must_use]
    pub fn out_dir(&self) -> &Path {
        &self.out
    }

    /// Renders every page `router` serves over `state` and writes it, then every file the
    /// router holds or serves from disk.
    ///
    /// A page at a fixed path is written at that path. A page whose template captures part of
    /// its address is written at each address it lists through
    /// [`Route::static_params`](crate::Route::static_params). A page left out with
    /// [`Route::static_export`](crate::Route::static_export) is not rendered, and neither is a
    /// template [`Router::retire`] keeps answering, which only redirects.
    ///
    /// A static export has no request: no reader, no session and no cookie. A page that
    /// renders without one is written as an anonymous reader sees it; one that cannot fails the
    /// export by name, unless it is left out.
    ///
    /// # Errors
    /// Before anything is written: [`StaticExportError::DynamicRouteUnlisted`] for a capturing
    /// page that lists no address, [`StaticExportError::ListingFailed`],
    /// [`StaticExportError::ParamsMismatch`] and [`StaticExportError::StateMismatch`] for a
    /// list that fails or does not fit its template, and [`StaticExportError::NeedsRequest`] for
    /// a page behind a layer only a signed-in caller passes. While writing:
    /// [`StaticExportError::NeedsRequest`] for a page that answers `401` or `403`,
    /// [`StaticExportError::PageRefused`] for one that answers anything else but `200`,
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
        // Every address is decided before a file is written, so a page that cannot be exported
        // is named while the folder is still as it was.
        let addresses = addresses(router, state, &mut report.left_out).await?;
        for address in in_every_language(router, addresses) {
            let html = render(router, state, &address).await?;
            self.write_file(&page_file(&address)?, &self.rebased(HTML, &html))?;
            debug!(address, bytes = html.len(), "wrote a page");
            report.pages.push(address);
        }
        if let Some(html) = not_found_page(router, state).await? {
            self.write_file(Path::new(NOT_FOUND_FILE), &self.rebased(HTML, &html))?;
            debug!(bytes = html.len(), "wrote the not-found page");
            report.not_found = true;
        }
        report.files = self.write_files(router)?;
        info!(
            pages = report.pages.len(),
            files = report.files,
            left_out = report.left_out.len(),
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
            let bytes = self.rebased(asset.content_type(), asset.bytes());
            self.write_file(&relative(path)?, &bytes)?;
            written += 1;
        }
        for (prefix, root) in router.disk_mounts() {
            written += self.copy_dir(root, &self.out.join(relative(prefix)?))?;
        }
        Ok(written)
    }

    /// Copies every file under `from` to the same place under `to`, and counts them.
    fn copy_dir(&self, from: &Path, to: &Path) -> Result<usize, StaticExportError> {
        fs::create_dir_all(to).map_err(|source| failed(to, source))?;
        let mut copied = 0;
        for entry in fs::read_dir(from).map_err(|source| failed(from, source))? {
            let entry = entry.map_err(|source| failed(from, source))?;
            let (source, target) = (entry.path(), to.join(entry.file_name()));
            if source.is_dir() {
                copied += self.copy_dir(&source, &target)?;
            } else {
                self.copy_file(&source, &target)?;
                copied += 1;
            }
        }
        Ok(copied)
    }

    /// Copies one file, a stylesheet or a page with its addresses under the base path.
    fn copy_file(&self, source: &Path, target: &Path) -> Result<(), StaticExportError> {
        let kind = match source.extension().and_then(|extension| extension.to_str()) {
            Some("css") => Some(CSS),
            Some("html" | "htm") => Some(HTML),
            _ => None,
        };
        match kind {
            Some(kind) if !self.base.is_empty() => {
                let bytes = fs::read(source).map_err(|error| failed(source, error))?;
                fs::write(target, self.rebased(kind, &bytes)).map_err(|error| failed(target, error))
            }
            _ => fs::copy(source, target)
                .map(drop)
                .map_err(|error| failed(source, error)),
        }
    }

    /// `bytes` of `content_type` with every address they name from the root of the site under
    /// the base path: a page's and a stylesheet's are rewritten, and every other file, or one
    /// that is not UTF-8, is as it was.
    fn rebased<'a>(&self, content_type: &str, bytes: &'a [u8]) -> Cow<'a, [u8]> {
        if self.base.is_empty() {
            return Cow::Borrowed(bytes);
        }
        let Ok(text) = std::str::from_utf8(bytes) else {
            return Cow::Borrowed(bytes);
        };
        if content_type.starts_with(HTML) {
            Cow::Owned(rebase_html(text, &self.base).into_bytes())
        } else if content_type.starts_with(CSS) {
            Cow::Owned(rebase_css(text, &self.base).into_bytes())
        } else {
            Cow::Borrowed(bytes)
        }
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

/// The content type of a page.
const HTML: &str = "text/html";

/// The content type of a stylesheet.
const CSS: &str = "text/css";

/// The file a static host answers an address it has no file for with.
const NOT_FOUND_FILE: &str = "404.html";

/// The status and body `router` answers a navigation to `address` with.
async fn navigate<S>(router: &Router<S>, state: &S, address: &str) -> (u16, Vec<u8>)
where
    S: Clone + Send + Sync + 'static,
{
    let headers: RequestHeaders = [
        (NAVIGATE_HEADER.to_owned(), "1".to_owned()),
        ("accept".to_owned(), HTML.to_owned()),
    ]
    .into_iter()
    .collect();
    let request = ServerRequest::new(Method::Get, address, state.clone()).with_headers(headers);
    let response = router.dispatch(request).await.buffered().await;
    (response.status(), response.into_body())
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
    match navigate(router, state, address).await {
        (200, html) => Ok(html),
        (status @ (401 | 403), _) => Err(StaticExportError::NeedsRequest {
            address: address.to_owned(),
            status,
        }),
        (status, _) => Err(StaticExportError::PageRefused {
            address: address.to_owned(),
            status,
        }),
    }
}

/// The router's not-found page, as it answers an address no route serves; `None` for a router
/// that has none, or that serves a `404.html` of its own.
async fn not_found_page<S>(
    router: &Router<S>,
    state: &S,
) -> Result<Option<Vec<u8>>, StaticExportError>
where
    S: Clone + Send + Sync + 'static,
{
    if !router.has_not_found_page() {
        return Ok(None);
    }
    let address = format!("/{NOT_FOUND_FILE}");
    match navigate(router, state, &address).await {
        (404, html) => Ok(Some(html)),
        (200, _) => Ok(None),
        (status, _) => Err(StaticExportError::PageRefused { address, status }),
    }
}

/// `addresses`, each at the address every language of the router's address space serves it
/// at; as they are for a router that has no address space, or one whose languages each have
/// an origin of their own.
fn in_every_language<S>(router: &Router<S>, addresses: Vec<String>) -> Vec<String>
where
    S: Send + Sync + 'static,
{
    let Some(space) = router.addresses() else {
        return addresses;
    };
    let mut served = BTreeSet::new();
    for address in addresses {
        let mut alternates: Vec<String> = space
            .alternates(&address)
            .into_iter()
            .filter(|(language, href)| language != "x-default" && is_root_path(href))
            .map(|(_, href)| href)
            .collect();
        if address == "/" {
            // A language served at its root only has no other page to be an alternate of.
            let root_only = space
                .prefixes()
                .iter()
                .filter(|(_, _, scope)| !scope.serves_every_page())
                .map(|(prefix, _, _)| space.address(prefix, "/"));
            alternates.extend(root_only);
        }
        if alternates.is_empty() {
            served.insert(address);
        } else {
            served.extend(alternates);
        }
    }
    served.into_iter().collect()
}

/// Whether `href` is a path from the root of the site, not a URL on another origin.
fn is_root_path(href: &str) -> bool {
    href.starts_with('/') && !href.starts_with("//")
}

/// Every address the export writes, sorted, and into `left_out` the template of every page left
/// out of it.
async fn addresses<S>(
    router: &Router<S>,
    state: &S,
    left_out: &mut Vec<String>,
) -> Result<Vec<String>, StaticExportError>
where
    S: Clone + Send + Sync + 'static,
{
    let mut addresses = BTreeSet::new();
    for route in router.page_routes() {
        if is_written(router, route, left_out)? {
            addresses.extend(addresses_of(route, state).await?);
        }
    }
    left_out.sort_unstable();
    Ok(addresses.into_iter().collect())
}

/// Whether the export writes the page `route` serves; a page left out is named in `left_out`.
fn is_written<S>(
    router: &Router<S>,
    route: &Route<S>,
    left_out: &mut Vec<String>,
) -> Result<bool, StaticExportError>
where
    S: Send + Sync + 'static,
{
    let template = route.pattern().raw();
    if route.skips_segments() {
        debug!(
            route = template,
            "a retired template only redirects; not exported"
        );
        return Ok(false);
    }
    if !route.is_exported() {
        debug!(route = template, "a page is left out of the export");
        left_out.push(template.to_owned());
        return Ok(false);
    }
    if route.needs_principal() || router.gates_every_route() {
        return Err(StaticExportError::NeedsRequest {
            address: template.to_owned(),
            status: 401,
        });
    }
    Ok(true)
}

/// The addresses of the page `route` serves: its path when that is fixed, else each address it
/// lists over `state`.
async fn addresses_of<S>(route: &Route<S>, state: &S) -> Result<Vec<String>, StaticExportError>
where
    S: Send + Sync + 'static,
{
    let pattern = route.pattern();
    let template = pattern.raw();
    if !pattern.captures_anything() {
        return Ok(vec![template.to_owned()]);
    }
    let Some(listing) = route.list_static_params(state) else {
        return Err(StaticExportError::DynamicRouteUnlisted {
            route: template.to_owned(),
        });
    };
    let listed = listing
        .await
        .map_err(|source| StaticExportError::ListingFailed {
            route: template.to_owned(),
            source,
        })?;
    debug!(
        route = template,
        addresses = listed.len(),
        "a page listed its addresses"
    );
    listed
        .iter()
        .map(|params| filled(pattern, params))
        .collect()
}

/// The address `pattern` names with its captures spelled by `params`, in path order.
fn filled(pattern: &RoutePattern, params: &StaticParams) -> Result<String, StaticExportError> {
    let names: Vec<&str> = pattern.params().collect();
    let values = params.values();
    let mismatch = || StaticExportError::ParamsMismatch {
        route: pattern.raw().to_owned(),
        captures: names.len(),
        given: format!("{values:?}"),
    };
    if names.len() != values.len() {
        return Err(mismatch());
    }
    let value_of = |name: &str| {
        names
            .iter()
            .position(|known| *known == name)
            .and_then(|at| values.get(at))
            .map(String::as_str)
    };
    let address = pattern.fill(value_of).ok_or_else(mismatch)?;
    // Read back through the template: an empty value, or a `/` in one segment, names another page.
    let captured = pattern.matches(&address).ok_or_else(mismatch)?;
    let same = captured
        .iter()
        .map(|(_, value)| value)
        .eq(values.iter().map(String::as_str));
    if !same || values.iter().any(String::is_empty) {
        return Err(mismatch());
    }
    Ok(address)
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

    /// A page that answers with the language it is rendered in.
    fn spoken(path: &str) -> Route<()> {
        Route::html(path, |ctx: HttpContext<()>| async move {
            let language = ctx
                .locale()
                .map_or("none", fundamental_core::i18n::Locale::language);
            Ok::<_, AnyError>(language.to_owned())
        })
    }

    /// Two pages served in English at the plain address and in Dutch under `/nl`, where `/why`
    /// is spelled `/nl/waarom`.
    fn bilingual_router() -> Router<()> {
        use std::sync::Arc;

        use fundamental_core::address::{AddressSpace, LocalePrefixSet, PageSlug, SlugTable};

        let prefixes = LocalePrefixSet::new()
            .with("nl", "nl-NL".parse().expect("tag"))
            .expect("nl");
        let slugs = SlugTable::builder()
            .page("/why", &[PageSlug::current("nl", "waarom")])
            .build()
            .expect("well formed");
        let space = AddressSpace::new(prefixes, slugs)
            .with_default_language("en".parse().expect("tag"))
            .expect("en is not prefixed");
        Router::<()>::new()
            .route(spoken("/"))
            .expect("unique route")
            .route(spoken("/why"))
            .expect("unique route")
            .with_addresses(Arc::new(space))
    }

    #[tokio::test]
    async fn a_page_is_written_at_its_address_in_every_language() {
        let out = TempDir::new().expect("a folder");

        let report = StaticExport::to(out.path())
            .write(&bilingual_router(), &())
            .await
            .unwrap_or_else(|error| panic!("{error}"));

        assert_eq!(report.pages.len(), 4, "{report:?}");
        assert_eq!(read(&out, "index.html"), "en");
        assert_eq!(read(&out, "why/index.html"), "en");
        assert_eq!(read(&out, "nl/index.html"), "nl");
        assert_eq!(read(&out, "nl/waarom/index.html"), "nl");
    }

    #[tokio::test]
    async fn the_not_found_page_is_written_as_404_html() {
        let router = Router::<()>::new()
            .route(page("/", "home"))
            .expect("unique route")
            .not_found(page("__not_found", "<h1>nothing here</h1>"));
        let out = TempDir::new().expect("a folder");

        let report = StaticExport::to(out.path())
            .write(&router, &())
            .await
            .expect("the export is written");

        assert!(report.not_found);
        assert_eq!(report.pages, ["/"]);
        assert_eq!(read(&out, "404.html"), "<h1>nothing here</h1>");
    }

    #[tokio::test]
    async fn a_router_with_no_not_found_page_writes_no_404_html() {
        let router = Router::<()>::new()
            .route(page("/", "home"))
            .expect("unique route");
        let out = TempDir::new().expect("a folder");

        let report = StaticExport::to(out.path())
            .write(&router, &())
            .await
            .expect("the export is written");

        assert!(!report.not_found);
        assert!(!out.path().join("404.html").exists());
    }

    #[tokio::test]
    async fn a_base_path_is_put_before_every_address_a_page_or_stylesheet_names() {
        let dist = TempDir::new().expect("a folder");
        fs::write(dist.path().join("theme.css"), "a{background:url(/bg.png)}").expect("a file");
        fs::write(dist.path().join("bg.png"), [0x89, b'P', b'N', b'G']).expect("a file");
        let router = Router::<()>::new()
            .route(page(
                "/",
                r#"<link rel="stylesheet" href="/app.css"><a href="/about">About</a><a href="https://example.com/">out</a>"#,
            ))
            .expect("unique route")
            .route(page("/about", r#"<img src="/static/bg.png">"#))
            .expect("unique route")
            .not_found(page("__not_found", r#"<a href="/">home</a>"#))
            .static_asset(
                "/app.css",
                StaticAsset::typed(b"@font-face{src:url('/font.woff2')}".to_vec(), "text/css"),
            )
            .static_dir("/static", dist.path())
            .expect("the folder loads");
        let out = TempDir::new().expect("a folder");

        StaticExport::to(out.path())
            .base_path("/docs")
            .expect("a base path")
            .write(&router, &())
            .await
            .expect("the export is written");

        assert_eq!(
            read(&out, "index.html"),
            r#"<link rel="stylesheet" href="/docs/app.css"><a href="/docs/about">About</a><a href="https://example.com/">out</a>"#
        );
        assert_eq!(
            read(&out, "about/index.html"),
            r#"<img src="/docs/static/bg.png">"#
        );
        assert_eq!(read(&out, "404.html"), r#"<a href="/docs/">home</a>"#);
        assert_eq!(
            read(&out, "app.css"),
            "@font-face{src:url('/docs/font.woff2')}"
        );
        assert_eq!(
            read(&out, "static/theme.css"),
            "a{background:url(/docs/bg.png)}"
        );
        assert_eq!(
            fs::read(out.path().join("static/bg.png")).expect("the file was copied"),
            [0x89, b'P', b'N', b'G']
        );
    }

    #[test]
    fn a_base_path_is_a_path_from_the_root_with_no_trailing_slash() {
        let base = |given: &str| {
            StaticExport::to("site")
                .base_path(given)
                .map(|export| export.base().to_owned())
        };

        assert_eq!(base("/docs").expect("a base path"), "/docs");
        assert_eq!(base("/docs/v1.2/").expect("a base path"), "/docs/v1.2");
        assert_eq!(base("/").expect("the root"), "");
        assert_eq!(base("").expect("the root"), "");
        for refused in ["docs", "//host", "/a//b", "/../x", "/a b", "/a\"b", "/a?b"] {
            let error = base(refused).expect_err("no base path");
            assert_eq!(error.error_code(), "EXPORT_009", "{refused}");
        }
    }

    #[tokio::test]
    async fn every_fixed_page_is_written_as_the_index_of_its_address() {
        let router = Router::<()>::new()
            .route(page("/", "home"))
            .expect("unique route")
            .route(page("/about/team", "team"))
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

        assert_eq!(refused.error_code(), "EXPORT_007");
        assert!(
            matches!(
                &refused,
                StaticExportError::NeedsRequest { address, status: 401 } if address == "/account"
            ),
            "{refused:?}"
        );
    }

    #[tokio::test]
    async fn a_page_that_fails_is_named_with_the_status_it_answered() {
        let router = Router::<()>::new()
            .route(Route::html("/broken", |_: HttpContext<()>| async {
                Err::<String, _>(AnyError::new(ServerError::deserialize("no".to_owned())))
            }))
            .expect("unique route");
        let out = TempDir::new().expect("a folder");

        let refused = StaticExport::to(out.path())
            .write(&router, &())
            .await
            .expect_err("the page fails");

        assert_eq!(refused.error_code(), "EXPORT_001");
        assert!(
            matches!(
                &refused,
                StaticExportError::PageRefused { address, status: 400 } if address == "/broken"
            ),
            "{refused:?}"
        );
    }

    #[derive(Clone)]
    struct Docs {
        items: Vec<&'static str>,
    }

    fn item_page(path: &str) -> Route<Docs> {
        Route::html(path, |ctx: HttpContext<Docs>| async move {
            let params: Vec<String> = ctx
                .params()
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            Ok::<_, AnyError>(params.join("&"))
        })
    }

    async fn export(
        router: &Router<Docs>,
        out: &TempDir,
    ) -> Result<StaticExportReport, StaticExportError> {
        let docs = Docs {
            items: vec!["money", "division"],
        };
        StaticExport::to(out.path()).write(router, &docs).await
    }

    #[tokio::test]
    async fn a_capturing_page_is_written_at_each_address_it_lists_from_the_state() {
        let router = Router::new()
            .route(
                item_page("/items/{name}")
                    .static_params(|docs: Docs| async move { Ok::<_, AnyError>(docs.items) }),
            )
            .expect("unique route");
        let out = TempDir::new().expect("a folder");

        let report = export(&router, &out).await.expect("the export is written");

        assert_eq!(report.pages, ["/items/division", "/items/money"]);
        assert_eq!(read(&out, "items/money/index.html"), "name=money");
        assert_eq!(read(&out, "items/division/index.html"), "name=division");
    }

    #[tokio::test]
    async fn a_lister_that_takes_nothing_needs_no_state_and_fills_every_capture_in_order() {
        let router = Router::new()
            .route(
                item_page("/{crate_name}/{*rest}").static_params(|(): ()| async {
                    Ok::<_, AnyError>(vec![["core", "money/struct.Money"], ["web", "index"]])
                }),
            )
            .expect("unique route");
        let out = TempDir::new().expect("a folder");

        let report = export(&router, &out).await.expect("the export is written");

        assert_eq!(report.pages, ["/core/money/struct.Money", "/web/index"]);
        assert_eq!(
            read(&out, "core/money/struct.Money/index.html"),
            "crate_name=core&rest=money/struct.Money"
        );
    }

    #[tokio::test]
    async fn a_capturing_page_that_lists_nothing_fails_the_export_by_its_route() {
        let router = Router::new()
            .route(item_page("/"))
            .expect("unique route")
            .route(item_page("/items/{name}"))
            .expect("unique route");
        let out = TempDir::new().expect("a folder");

        let refused = export(&router, &out).await.expect_err("no addresses");

        assert_eq!(refused.error_code(), "EXPORT_004");
        assert!(refused.to_string().contains("/items/{name}"), "{refused}");
        // Refused before anything was written.
        assert!(!out.path().join("index.html").exists());
    }

    #[tokio::test]
    async fn a_page_left_out_is_neither_rendered_nor_asked_for_its_addresses() {
        let router = Router::new()
            .route(item_page("/"))
            .expect("unique route")
            .route(item_page("/items/{name}").static_export(false))
            .expect("unique route")
            .route(
                Route::html("/account", |_: HttpContext<Docs>| async {
                    Err::<String, _>(AnyError::new(ServerError::unauthenticated()))
                })
                .static_export(false),
            )
            .expect("unique route");
        let out = TempDir::new().expect("a folder");

        let report = export(&router, &out).await.expect("the export is written");

        assert_eq!(report.pages, ["/"]);
        assert_eq!(report.left_out, ["/account", "/items/{name}"]);
        assert!(!out.path().join("account").exists());
    }

    /// The router of one capturing page that lists `listed` as the one address it has.
    fn misfit_router(listed: Vec<&'static str>) -> Router<Docs> {
        let list = move |(): ()| {
            let listed = listed.clone();
            async move { Ok::<_, AnyError>(vec![listed]) }
        };
        Router::new()
            .route(item_page("/items/{name}").static_params(list))
            .expect("unique route")
    }

    #[tokio::test]
    async fn a_list_that_does_not_fill_the_template_is_refused() {
        for listed in [vec!["a", "b"], vec![], vec![""], vec!["a/b"]] {
            let out = TempDir::new().expect("a folder");

            let refused = export(&misfit_router(listed), &out)
                .await
                .expect_err("a misfit");

            assert_eq!(refused.error_code(), "EXPORT_006", "{refused}");
        }
    }

    #[tokio::test]
    async fn a_list_that_fails_names_its_route_and_keeps_the_cause() {
        let router = Router::new()
            .route(item_page("/items/{name}").static_params(|(): ()| async {
                Err::<Vec<String>, _>(AnyError::new(ServerError::unauthenticated()))
            }))
            .expect("unique route");
        let out = TempDir::new().expect("a folder");

        let refused = export(&router, &out).await.expect_err("the list fails");

        assert_eq!(refused.error_code(), "EXPORT_005");
        assert!(std::error::Error::source(&refused).is_some(), "{refused:?}");
    }

    #[tokio::test]
    async fn a_lister_over_another_state_is_refused_by_its_route() {
        let router = Router::new()
            .route(
                item_page("/items/{name}")
                    .static_params(|_: u8| async { Ok::<_, AnyError>(vec!["a"]) }),
            )
            .expect("unique route");
        let out = TempDir::new().expect("a folder");

        let refused = export(&router, &out).await.expect_err("another state");

        assert_eq!(refused.error_code(), "EXPORT_005");
        let cause = std::error::Error::source(&refused).expect("a cause");
        assert!(cause.to_string().contains("u8"), "{cause}");
    }

    #[tokio::test]
    async fn a_page_behind_sign_in_fails_the_export_by_name_before_it_is_rendered() {
        let router = Router::new()
            .route(item_page("/account").middleware(crate::auth))
            .expect("unique route");
        let out = TempDir::new().expect("a folder");

        let refused = export(&router, &out).await.expect_err("needs a reader");

        assert_eq!(refused.error_code(), "EXPORT_007");
        assert!(
            matches!(
                &refused,
                StaticExportError::NeedsRequest { address, status: 401 } if address == "/account"
            ),
            "{refused:?}"
        );
    }

    #[tokio::test]
    async fn a_retired_template_is_not_a_page_to_write() {
        let router = Router::new()
            .route(item_page("/about"))
            .expect("unique route")
            .retire("/company", "/about")
            .expect("a free path");
        let out = TempDir::new().expect("a folder");

        let report = export(&router, &out).await.expect("the export is written");

        assert_eq!(report.pages, ["/about"]);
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
