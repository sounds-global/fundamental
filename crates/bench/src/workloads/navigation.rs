//! A page with nested layouts rendered as a navigation render, as a served page answers a
//! request that carries the navigation request header.

use std::pin::pin;

use fundamental_server::{HttpContext, RequestHeaders};
use fundamental_web::{
    NAVIGATE_HEADER, NAVIGATION_RENDER_HEADER, PageContext, render_page_stream, slot,
};
use futures::StreamExt;
use leptos::prelude::*;
use tokio::{runtime::Runtime, task::yield_now};

/// How many rows the page's resource loads.
pub const ROWS: usize = 20;

/// The fallback the resource's `<Suspense/>` shows while it is pending.
const PENDING: &str = "Loading projects";

/// A navigation render's answer: the document and whether it named itself one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Navigated {
    /// The document, sent whole.
    pub document: String,
    /// Whether the answer carried the navigation render's response header.
    pub named: bool,
}

/// The runtime a navigation render waits for its resources on.
#[derive(Debug)]
pub struct NavigationRender {
    runtime: Runtime,
}

impl NavigationRender {
    /// The runtime, built once as a server builds it.
    ///
    /// # Panics
    ///
    /// When the operating system refuses a current-thread runtime: the bench cannot run.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "a bench fixture; a runtime that cannot start ends the run"
    )]
    pub fn new() -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread runtime");
        Self { runtime }
    }

    /// Renders the page once as a navigation render: a request with the navigation request
    /// header, its resource awaited and the document collected whole. None if the page refused
    /// or its body was not UTF-8.
    #[must_use]
    pub fn render(&self) -> Option<Navigated> {
        let ctx = navigation();
        let document = self.runtime.block_on(async {
            let response = render_page_stream(&ctx, page, document).await.ok()?;
            let mut stream = pin!(response.into_stream());
            let mut body = Vec::new();
            while let Some(chunk) = stream.next().await {
                body.extend_from_slice(&chunk.ok()?);
            }
            String::from_utf8(body).ok()
        })?;
        let named = ctx
            .response_headers()
            .take()
            .iter()
            .any(|(name, _)| name == NAVIGATION_RENDER_HEADER);
        Some(Navigated { document, named })
    }
}

impl Default for NavigationRender {
    fn default() -> Self {
        Self::new()
    }
}

/// A request for `/teams/sounds/projects` that carries the navigation request header.
fn navigation() -> HttpContext<()> {
    let headers: RequestHeaders = [(NAVIGATE_HEADER.to_owned(), "1".to_owned())]
        .into_iter()
        .collect();
    let params = [("team".to_owned(), "sounds".to_owned())]
        .into_iter()
        .collect();
    HttpContext::new((), "bench")
        .with_params(params)
        .with_headers(headers)
}

fn document(_: &PageContext, body: &str) -> String {
    format!("<!doctype html><html><head><title>Projects</title></head><body>{body}</body></html>")
}

/// The root layout around the team's layout around the page, each in its slot.
fn page() -> impl IntoView {
    slot(
        "bench::layout",
        "/",
        view! {
            <header>
                <nav>
                    <a href="/">"Home"</a>
                    <a href="/teams/sounds/projects">"Projects"</a>
                </nav>
            </header>
            {slot(
                "bench::teams::layout",
                "/teams/[team]",
                view! {
                    <aside>
                        <a href="/teams/sounds">"Sounds"</a>
                    </aside>
                    <main>{projects()}</main>
                },
            )}
        },
    )
}

/// The page: a list that a non-blocking resource loads.
fn projects() -> impl IntoView {
    let names = Resource::new(
        || (),
        |()| async {
            yield_now().await;
            (0..ROWS)
                .map(|index| format!("Project {index}"))
                .collect::<Vec<_>>()
        },
    );
    view! {
        <h1>"Projects"</h1>
        <Suspense fallback=|| view! { <p>{PENDING}</p> }>
            {move || Suspend::new(async move {
                let names = names.await;
                view! {
                    <ul>
                        {names
                            .into_iter()
                            .map(|name| view! { <li class="row">{name}</li> })
                            .collect_view()}
                    </ul>
                }
            })}
        </Suspense>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn navigated() -> Navigated {
        NavigationRender::new().render().expect("the page renders")
    }

    #[test]
    fn the_answer_names_itself_a_navigation_render() {
        assert!(navigated().named);
    }

    #[test]
    fn both_layouts_wrap_the_page_in_a_slot() {
        let document = navigated().document;
        assert_eq!(document.matches("<!--slot:").count(), 2, "{document}");
        assert_eq!(document.matches("<!--/slot:").count(), 2, "{document}");
    }

    #[test]
    fn the_resource_is_resolved_in_place_with_no_script() {
        let document = navigated().document;
        assert_eq!(document.matches("<li").count(), ROWS, "{document}");
        assert!(document.contains("Project 19"), "{document}");
        assert!(!document.contains(PENDING), "{document}");
        let (_, body) = document.split_once("<body>").expect("a body");
        assert!(!body.contains("<script"), "{document}");
        assert!(!body.contains("<template"), "{document}");
    }

    #[test]
    fn a_fixture_renders_again_and_again() {
        let fixture = NavigationRender::new();
        let first = fixture.render().expect("the first render");
        let second = fixture.render().expect("the second render");
        assert_eq!(first.document.len(), second.document.len());
    }
}
