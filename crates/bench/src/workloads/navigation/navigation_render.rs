use std::error::Error;
use std::fmt::Debug;
use std::pin::pin;
use std::sync::Arc;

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

use super::Navigated;
use crate::BenchError;

/// How many rows the page's resource loads.
pub const ROWS: usize = 20;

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
            .map_err(|cause| failed("start its runtime", cause))
            .inspect_err(log_failure)
    }

    /// Renders the page once as a navigation render: a request with the navigation request
    /// header, its resource awaited and the document collected whole.
    ///
    /// # Errors
    ///
    /// [`BenchError::Workload`] naming the step that failed: the page refused, a chunk of its
    /// body failed, or the body was not UTF-8.
    pub fn render(&self) -> Result<Navigated, BenchError> {
        self.render_page(page)
    }

    /// Renders `view_fn` as a navigation render at the page's address, in the render's span,
    /// and logs a failure there.
    #[instrument(name = "bench.navigation_render.render", skip_all)]
    fn render_page<F, V>(&self, view_fn: F) -> Result<Navigated, BenchError>
    where
        F: FnOnce() -> V,
        V: IntoView + 'static,
    {
        self.render_view(view_fn).inspect_err(log_failure)
    }

    /// Renders `view_fn` and collects the document and the answer's headers.
    fn render_view<F, V>(&self, view_fn: F) -> Result<Navigated, BenchError>
    where
        F: FnOnce() -> V,
        V: IntoView + 'static,
    {
        let ctx = navigation_request();
        let document = self.runtime.block_on(async {
            let response = render_page_stream(&ctx, view_fn, shell_document)
                .await
                .map_err(|cause| failed("render the page", cause))?;
            let mut stream = pin!(response.into_stream());
            let mut body = Vec::new();
            while let Some(chunk) = stream.next().await {
                body.extend_from_slice(&chunk.map_err(|cause| failed("read the body", cause))?);
            }
            String::from_utf8(body).map_err(|cause| failed("read the body as UTF-8", cause))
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

/// The [`Workload`](BenchError::Workload) error for the navigation render's `step`, with
/// `cause` kept as its source.
fn failed(step: &str, cause: impl Error + Send + Sync + 'static) -> BenchError {
    BenchError::Workload {
        workload: "navigation".to_owned(),
        step: step.to_owned(),
        source: Arc::new(cause),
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
    use fundamental_observability::testing::CapturedLogs;
    use fundamental_server::ServerError;
    use fundamental_web::use_query_prefetch;
    use tracing::subscriber::with_default;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::registry;

    use super::*;

    /// What `run` answers, and the text it logged, each new span included.
    fn logged<T>(run: impl FnOnce() -> T) -> (T, String) {
        let captured = CapturedLogs::default();
        let answer = with_default(registry().with(captured.layer()), run);
        (answer, captured.text())
    }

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
                    // The blocking query's refusal is what refuses the page, so its value is
                    // never shown.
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
        assert_eq!(error.http_status_code(), 500);
        assert!(
            matches!(&error, BenchError::Workload { workload, step, .. }
                if workload == "navigation" && step == "render the page"),
            "{error:?}"
        );
    }

    #[test]
    fn a_refused_page_keeps_the_renderer_error_as_its_source() {
        let fixture = NavigationRender::new().expect("a runtime");
        let error = fixture
            .render_page(refusing_page)
            .expect_err("the page refuses");
        let source = Error::source(&error).expect("the renderer's error");
        assert_ne!(source.to_string(), error.to_string(), "{error:?}");
    }

    #[test]
    fn a_step_keeps_its_cause_as_the_source() {
        let invalid = String::from_utf8(vec![0xff]).expect_err("not UTF-8");
        let error = failed("read the body as UTF-8", invalid.clone());
        assert_eq!(error.error_code(), "BENCH_015");
        assert_eq!(error.http_status_code(), 500);
        assert_eq!(
            error.to_string(),
            "the navigation workload could not read the body as UTF-8"
        );
        let source = Error::source(&error).expect("the decoder's error");
        assert_eq!(source.to_string(), invalid.to_string());
    }

    #[test]
    fn a_render_opens_its_span() {
        let fixture = NavigationRender::new().expect("a runtime");
        let (rendered, logs) = logged(|| fixture.render());
        rendered.expect("the page renders");
        assert!(logs.contains("bench.navigation_render.render"), "{logs}");
        assert!(!logs.contains("ERROR"), "{logs}");
    }

    #[test]
    fn a_refused_render_logs_the_error_in_its_span() {
        let fixture = NavigationRender::new().expect("a runtime");
        let (refused, logs) = logged(|| fixture.render_page(refusing_page));
        refused.expect_err("the page refuses");
        let events: Vec<&str> = logs
            .lines()
            .filter(|line| line.contains("ERROR") && line.contains("navigation_render:"))
            .collect();
        assert_eq!(events.len(), 1, "{logs}");
        assert!(
            events[0].contains("ERROR bench.navigation_render.render:"),
            "{logs}"
        );
        assert!(events[0].contains("render the page"), "{logs}");
        assert!(events[0].contains("the projects are unreachable"), "{logs}");
    }

    #[test]
    fn a_runtime_start_opens_its_span() {
        let (fixture, logs) = logged(NavigationRender::new);
        fixture.expect("a runtime");
        assert!(logs.contains("bench.navigation_render.new"), "{logs}");
    }
}
