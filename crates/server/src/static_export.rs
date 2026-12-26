//! [`StaticExport`], a router's pages and files written as a folder any static host serves.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tracing::{debug, info, instrument};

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
        for address in addresses {
            let html = render(router, state, &address).await?;
            self.write_file(&page_file(&address)?, &html)?;
            debug!(address, bytes = html.len(), "wrote a page");
            report.pages.push(address);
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
        status @ (401 | 403) => Err(StaticExportError::NeedsRequest {
            address: address.to_owned(),
            status,
        }),
        status => Err(StaticExportError::PageRefused {
            address: address.to_owned(),
            status,
        }),
    }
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
