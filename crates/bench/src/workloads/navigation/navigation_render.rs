use std::fmt::{Debug, Display};
use std::pin::pin;

use fundamental_server::{HttpContext, RequestHeaders};
use fundamental_web::{
    NAVIGATE_HEADER, NAVIGATION_RENDER_HEADER, PageContext, render_page_stream, slot,
};
use futures::StreamExt;
use leptos::prelude::*;
use tokio::{
    runtime::{Builder, Runtime},
    task::yield_now,
};
use tracing::{error, instrument};

use super::{Navigated, ROWS};
use crate::BenchError;

/// The fallback the resource's `<Suspense/>` shows while it is pending.
const PENDING: &str = "Loading projects";

/// The runtime a navigation render waits for its resources on.
#[derive(Debug)]
pub struct NavigationRender {
    runtime: Runtime,
}

impl NavigationRender {
    /// The runtime, built once as a server builds it.
    ///
    /// # Errors
    ///
    /// [`BenchError::Workload`] when the operating system refuses a current-thread runtime.
    #[instrument(name = "bench.navigation_render.new")]
    pub fn new() -> Result<Self, BenchError> {
        Builder::new_current_thread()
            .enable_all()
            .build()
            .map(|runtime| Self { runtime })
            .map_err(|cause| failed("start its runtime", &cause))
            .inspect_err(log_failure)
    }

    /// Renders the page once as a navigation render: a request with the navigation request
    /// header, its resource awaited and the document collected whole.
    ///
    /// # Errors
    ///
    /// [`BenchError::Workload`] naming the step that failed: the page refused, a chunk of its
    /// body failed, or the body was not UTF-8.
    #[instrument(name = "bench.navigation_render.render", skip(self))]
    pub fn render(&self) -> Result<Navigated, BenchError> {
        self.render_page(page).inspect_err(log_failure)
    }

    /// Renders `view_fn` as a navigation render at the page's address.
    fn render_page<F, V>(&self, view_fn: F) -> Result<Navigated, BenchError>
    where
        F: FnOnce() -> V,
        V: IntoView + 'static,
    {
        let ctx = navigation_request();
        let document = self.runtime.block_on(async {
            let response = render_page_stream(&ctx, view_fn, shell_document)
                .await
                .map_err(|cause| failed("render the page", &cause))?;
            let mut stream = pin!(response.into_stream());
            let mut body = Vec::new();
            while let Some(chunk) = stream.next().await {
                body.extend_from_slice(&chunk.map_err(|cause| failed("read the body", &cause))?);
            }
            String::from_utf8(body).map_err(|cause| failed("read the body as UTF-8", &cause))
        })?;
        let has_navigation_render_header = ctx
            .response_headers()
            .take()
            .iter()
            .any(|(name, _)| name == NAVIGATION_RENDER_HEADER);
        Ok(Navigated {
            document,
            has_navigation_render_header,
        })
    }
}

/// The [`Workload`](BenchError::Workload) error for the navigation render's `step`.
fn failed(step: &str, cause: &impl Display) -> BenchError {
    BenchError::Workload {
        workload: "navigation".to_owned(),
        step: step.to_owned(),
        cause: cause.to_string(),
    }
}

fn log_failure(failure: &impl Debug) {
    error!(error = ?failure);
}

/// A request for `/teams/sounds/projects` that carries the navigation request header.
fn navigation_request() -> HttpContext<()> {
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

/// The shell the rendered body is placed in.
fn shell_document(_: &PageContext, body: &str) -> String {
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
    use fundamental_core::{AnyError, Error as _};
    use fundamental_server::ServerError;
    use fundamental_web::use_query_prefetch;

    use super::*;

    fn navigated() -> Navigated {
        NavigationRender::new()
            .and_then(|fixture| fixture.render())
            .expect("the page renders")
    }

    /// A page whose blocking query fails, so the page refuses.
    fn refusing_page() -> impl IntoView {
        let names = use_query_prefetch!(@blocking || async {
            Err::<Vec<String>, AnyError>(AnyError::new(ServerError::internal(
                "the projects are unreachable",
            )))
        });
        view! {
            <Suspense fallback=|| ()>
                {move || Suspend::new(async move {
                    let resource = *names;
                    let _ = resource.await;
                })}
            </Suspense>
        }
    }

    #[test]
    fn the_answer_carries_the_navigation_render_header() {
        assert!(navigated().has_navigation_render_header);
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
        let fixture = NavigationRender::new().expect("a runtime");
        let first = fixture.render().expect("the first render");
        let second = fixture.render().expect("the second render");
        assert_eq!(first.document.len(), second.document.len());
    }

    #[test]
    fn a_refused_page_names_the_step_that_failed() {
        let fixture = NavigationRender::new().expect("a runtime");
        let error = fixture
            .render_page(refusing_page)
            .expect_err("the page refuses");
        assert_eq!(error.error_code(), "BENCH_015");
        assert!(
            matches!(&error, BenchError::Workload { workload, step, .. }
                if workload == "navigation" && step == "render the page"),
            "{error:?}"
        );
    }
}
