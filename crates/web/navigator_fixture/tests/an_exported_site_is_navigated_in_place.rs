//! The fixture written as a static site, served by a plain file server that knows nothing of
//! the framework, navigates in place as the served app does: at the root of its host and
//! under a base path.

use std::path::{Path, PathBuf};
use std::time::Duration;

use fundamental::web::StaticExport;
use fundamental_navigator_fixture::{Fixture, Islands, in_the_browser_with};
use fundamental_test_browser::Page;
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

/// How long the page has to show what a step leads to.
const SOON: Duration = Duration::from_secs(15);

/// True once the page's islands are alive and no navigation is under way.
const READY: &str = "document.documentElement.dataset.hydration === 'complete' \
    && document.documentElement.dataset.navigation === 'idle'";

/// A static file server over one folder, as a static host serves an exported site: a folder
/// is answered with its `index.html`, after a redirect to its address with a trailing slash;
/// an address that names nothing is answered `404` with the folder's `404.html`.
struct StaticHost {
    origin: String,
    serving: JoinHandle<()>,
}

impl StaticHost {
    /// Serves `root` on a loopback port, at `base` (empty, or a path such as `/docs`).
    async fn serve(root: &Path, base: &'static str) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("a loopback port");
        let origin = format!("http://{}", listener.local_addr().expect("its address"));
        let root = root.to_path_buf();
        let serving = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(answer(stream, root.clone(), base));
            }
        });
        Self { origin, serving }
    }

    /// The host's address for `path`, which starts with `/`.
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.origin)
    }
}

impl Drop for StaticHost {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

/// Answers the one request `stream` carries from the files under `root`.
async fn answer(mut stream: TcpStream, root: PathBuf, base: &'static str) {
    let mut request = Vec::new();
    let mut chunk = [0_u8; 2048];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(read) => request.extend_from_slice(&chunk[..read]),
        }
    }
    let request = String::from_utf8_lossy(&request);
    let target = request.split_ascii_whitespace().nth(1).unwrap_or("/");
    let path = target.split(['?', '#']).next().unwrap_or("/");
    let (status, headers, body) = found(&root, base, path);
    let head = format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    // A browser that went away has nothing to be told.
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(&body).await;
    let _ = stream.shutdown().await;
}

/// The status line's end, the headers and the body a static host answers `path` with.
fn found(root: &Path, base: &str, path: &str) -> (&'static str, String, Vec<u8>) {
    let not_found = || {
        let page = std::fs::read(root.join("404.html")).unwrap_or_default();
        (
            "404 Not Found",
            "Content-Type: text/html; charset=utf-8\r\n".to_owned(),
            page,
        )
    };
    let Some(inside) = path.strip_prefix(base).filter(|rest| rest.starts_with('/')) else {
        return not_found();
    };
    if inside.split('/').any(|segment| segment == "..") {
        return not_found();
    }
    let file = root.join(inside.trim_start_matches('/'));
    if file.is_dir() && !path.ends_with('/') {
        return (
            "301 Moved Permanently",
            format!("Location: {path}/\r\n"),
            Vec::new(),
        );
    }
    let file = if file.is_dir() {
        file.join("index.html")
    } else {
        file
    };
    match std::fs::read(&file) {
        Ok(body) => (
            "200 OK",
            format!("Content-Type: {}\r\n", content_type(&file)),
            body,
        ),
        Err(_) => not_found(),
    }
}

/// The content type a static host gives `file`, by its extension.
fn content_type(file: &Path) -> &'static str {
    match file.extension().and_then(|extension| extension.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("css") => "text/css; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Waits until `condition` holds, failing with what the console holds when it never does.
async fn until(page: &Page, condition: &str) {
    if let Err(error) = page.wait_for(condition, SOON).await {
        panic!(
            "`{condition}` never held: {error}; the console: {:?}; the requests: {:?}",
            page.console(),
            page.requests()
        );
    }
}

/// True once the page whose heading is `heading` is on screen and the navigation to it over.
fn shows(heading: &str) -> String {
    format!("document.querySelector('main h1')?.textContent === '{heading}' && {READY}")
}

/// Reads `expression` in the page.
async fn read<T: serde::de::DeserializeOwned>(page: &Page, expression: &str) -> T {
    page.eval(expression)
        .await
        .unwrap_or_else(|error| panic!("`{expression}` is not read: {error}"))
}

/// Opens the exported site's first page at `url`, waits until it is alive, and leaves a mark
/// on the window that only a page load takes away.
async fn open_marked(page: &Page, url: &str) {
    page.goto(url)
        .await
        .unwrap_or_else(|error| panic!("{url} does not load: {error}"));
    until(page, &shows("Home")).await;
    assert!(read::<bool>(page, "(window.__kept = true)").await);
}

/// Clicks the first element `selector` names.
async fn click(page: &Page, selector: &str) {
    page.click(selector)
        .await
        .unwrap_or_else(|error| panic!("`{selector}` is not clicked: {error}"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_site_at_the_root_of_its_host_swaps_its_pages() {
    in_the_browser_with(Islands::Real, async |page: &Page, _served: &Fixture| {
        let out = tempdir().expect("a folder");
        Fixture::export_with(Islands::Real, &StaticExport::to(out.path()))
            .await
            .unwrap_or_else(|error| panic!("{error:?}"));
        let host = StaticHost::serve(out.path(), "").await;
        open_marked(page, &host.url("/")).await;

        click(page, "nav a[href='/second']").await;
        until(page, &shows("Second")).await;
        assert_eq!(read::<String>(page, "location.pathname").await, "/second/");
        assert_eq!(read::<String>(page, "document.title").await, "Second");

        click(page, "nav a[href='/']").await;
        until(page, &shows("Home")).await;
        click(page, "main button").await;
        until(
            page,
            "document.querySelector('main button').textContent === 'Page clicks: 1'",
        )
        .await;

        let _: bool = read(page, "(history.back(), true)").await;
        until(page, &shows("Second")).await;

        assert!(
            read::<bool>(page, "window.__kept === true").await,
            "a page of the exported site was loaded, not swapped"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_the_site_does_not_have_shows_its_404_page_in_place() {
    in_the_browser_with(Islands::Real, async |page: &Page, _served: &Fixture| {
        let out = tempdir().expect("a folder");
        Fixture::export_with(Islands::Real, &StaticExport::to(out.path()))
            .await
            .unwrap_or_else(|error| panic!("{error:?}"));
        let host = StaticHost::serve(out.path(), "").await;
        open_marked(page, &host.url("/")).await;

        click(page, "nav a[href='/nowhere']").await;
        until(page, &shows("No such page")).await;

        assert_eq!(read::<String>(page, "location.pathname").await, "/nowhere");
        assert!(read::<bool>(page, "window.__kept === true").await);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_site_under_a_base_path_swaps_its_pages_under_it() {
    in_the_browser_with(Islands::Real, async |page: &Page, _served: &Fixture| {
        let out = tempdir().expect("a folder");
        let export = StaticExport::to(out.path())
            .base_path("/docs")
            .expect("a base path");
        Fixture::export_with(Islands::Real, &export)
            .await
            .unwrap_or_else(|error| panic!("{error:?}"));
        let host = StaticHost::serve(out.path(), "/docs").await;
        open_marked(page, &host.url("/docs/")).await;

        click(page, "nav a[href='/docs/second']").await;
        until(page, &shows("Second")).await;
        assert_eq!(
            read::<String>(page, "location.pathname").await,
            "/docs/second/"
        );

        click(page, "nav a[href='/docs/']").await;
        until(page, &shows("Home")).await;
        click(page, "main button").await;
        until(
            page,
            "document.querySelector('main button').textContent === 'Page clicks: 1'",
        )
        .await;

        assert!(
            read::<bool>(page, "window.__kept === true").await,
            "a page under the base path was loaded, not swapped"
        );
    })
    .await;
}
