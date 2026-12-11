//! A `POST` form is sent once, through the navigator, and its answer is shown without a page
//! refresh: a redirect's page as a new history entry, a page that is not redirected in place of
//! the entry. A `POST` is never sent a second time, whatever the answer. Every test counts the
//! `POST` requests it recorded.
//!
//! `/post` holds a form for each case; its actions are in `src/routes.rs`.

use fundamental_navigator_fixture::{
    Fixture, UNTIL_SHOWN, assert_no_console_error, assert_no_document_since, in_the_browser,
    literal, open, requests_since, run, until_live,
};
use fundamental_test_browser::{Page, ResourceType, SeenRequest};
use serde_json::Value;

/// Starts recording, in `window.__seen`, each state the navigation event reports.
async fn watch_navigation(page: &Page) {
    run(
        page,
        "window.__seen = []; document.addEventListener('fundamental:navigation', (event) => { \
         const { state, cause, outcome } = event.detail; \
         window.__seen.push([state, cause, outcome ?? ''].join(':')); })",
    )
    .await;
}

/// What [`watch_navigation`] recorded.
async fn navigation_seen(page: &Page) -> Vec<String> {
    page.eval("window.__seen").await.expect("the events")
}

/// Waits until the page at `path` is shown and the navigation has ended.
async fn until_at(page: &Page, path: &str) {
    page.wait_for(
        &format!(
            "location.pathname === {} && \
             document.documentElement.getAttribute('data-navigation') !== 'pending' && \
             document.readyState === 'complete'",
            literal(path)
        ),
        UNTIL_SHOWN,
    )
    .await
    .expect("the page is shown");
}

/// The address and history length the page is at.
async fn at(page: &Page) -> Value {
    page.eval("({ search: location.search, path: location.pathname, history: history.length })")
        .await
        .expect("the address is read")
}

/// The `POST` requests the page made after its first `before`.
fn posts_since(page: &Page, before: usize) -> Vec<SeenRequest> {
    requests_since(page, before)
        .into_iter()
        .filter(|request| request.method == "POST")
        .collect()
}

/// The text of the page's first heading.
async fn heading(page: &Page) -> String {
    page.eval("document.querySelector('h1').textContent")
        .await
        .expect("the heading")
}

/// Whether the page made a document request for `path` after its first `before` requests.
fn loaded_whole(page: &Page, before: usize, path: &str) -> bool {
    requests_since(page, before).iter().any(|request| {
        request.resource == ResourceType::Document
            && request
                .url
                .split('?')
                .next()
                .is_some_and(|url| url.ends_with(path))
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_form_that_redirects_is_sent_once_and_shows_the_page_it_redirects_to() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/post").await;
        let before = at(page).await;
        let requests = page.requests().len();
        watch_navigation(page).await;
        page.click("#redirecting-go")
            .await
            .expect("the button is pressed");
        until_at(page, "/second").await;

        let after = at(page).await;
        assert_eq!(after["search"], "?from=post", "{after}");
        assert_eq!(
            after["history"].as_u64(),
            before["history"].as_u64().map(|length| length + 1),
            "one entry was added: {after}"
        );
        assert_eq!(heading(page).await, "Second");
        assert_no_document_since(page, requests);
        let posts = posts_since(page, requests);
        assert_eq!(posts.len(), 1, "{posts:?}");
        // The fields and the pressed button, as the browser sends them.
        assert_eq!(posts[0].body.as_deref(), Some("text=milk&send=yes"));
        assert_eq!(posts[0].status, Some(303));
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_form_is_declared_as_a_navigation_caused_by_the_form() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/post").await;
        watch_navigation(page).await;
        page.click("#redirecting-go")
            .await
            .expect("the button is pressed");
        until_at(page, "/second").await;

        assert_eq!(
            navigation_seen(page).await,
            ["pending:form:", "idle:form:swap"],
            "the cause is the form"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reload_after_a_redirected_form_loads_the_page_and_sends_nothing() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/post").await;
        page.click("#redirecting-go")
            .await
            .expect("the button is pressed");
        until_at(page, "/second").await;

        let requests = page.requests().len();
        run(page, "location.reload()").await;
        until_live(page).await;
        assert_eq!(at(page).await["path"], "/second");
        assert!(posts_since(page, requests).is_empty());
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_press_while_the_form_is_on_its_way_sends_nothing() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/post").await;
        let requests = page.requests().len();
        // Both submits happen before the first answer can arrive.
        run(
            page,
            "(() => { const form = document.querySelector('#redirecting-go').form; \
             form.requestSubmit(); form.requestSubmit(); })()",
        )
        .await;
        until_at(page, "/second").await;

        let posts = posts_since(page, requests);
        assert_eq!(posts.len(), 1, "the form was sent once: {posts:?}");
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_form_answered_with_its_errors_is_shown_in_place_of_its_entry() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/post").await;
        let before = at(page).await;
        let requests = page.requests().len();
        watch_navigation(page).await;
        page.click("#erroring-go")
            .await
            .expect("the button is pressed");
        until_at(page, "/post/errors").await;

        let after = at(page).await;
        assert_eq!(
            after["history"], before["history"],
            "the entry was replaced: {after}"
        );
        assert_eq!(heading(page).await, "Fix the form");
        let field: String = page
            .eval("document.querySelector('#retry-text').value")
            .await
            .expect("the field");
        assert_eq!(field, "what the server rendered");
        let problem: String = page
            .eval("document.querySelector('.problem').textContent")
            .await
            .expect("the error");
        assert!(!problem.is_empty());
        assert_no_document_since(page, requests);
        let posts = posts_since(page, requests);
        assert_eq!(posts.len(), 1, "{posts:?}");
        assert_eq!(posts[0].body.as_deref(), Some("text=mine"));
        assert_eq!(posts[0].status, Some(400));
        assert_eq!(
            navigation_seen(page).await,
            ["pending:form:", "idle:form:swap"]
        );
        // The browser itself says in the console that the answer was a 400; nothing else is an
        // error.
        let errors: Vec<_> = page
            .console()
            .into_iter()
            .filter(|line| line.level == "error" || line.level == "exception")
            .filter(|line| !line.text.starts_with("Failed to load resource"))
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_formmethod_on_the_pressed_button_is_honoured() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/post").await;
        let requests = page.requests().len();
        page.click("#redirecting-get")
            .await
            .expect("the button is pressed");
        until_at(page, "/filtered").await;
        assert_eq!(at(page).await["search"], "?text=milk&send=get");
        assert!(
            posts_since(page, requests).is_empty(),
            "a GET was sent, no POST"
        );

        open(page, fixture, "/post").await;
        let requests = page.requests().len();
        page.click("#searching-post")
            .await
            .expect("the button is pressed");
        until_at(page, "/second").await;
        let posts = posts_since(page, requests);
        assert_eq!(posts.len(), 1, "{posts:?}");
        assert_eq!(posts[0].body.as_deref(), Some("q=milk"));
        assert_no_document_since(page, requests);
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_multipart_form_and_a_form_with_a_target_are_left_to_the_browser() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/post").await;
        watch_navigation(page).await;
        // The last listener of the event's path: it records whether the navigator cancelled the
        // submit, then cancels it itself, so the browser sends nothing.
        run(
            page,
            "window.__submits = []; window.addEventListener('submit', (event) => { \
             window.__submits.push([event.target.id, event.defaultPrevented]); \
             event.preventDefault(); })",
        )
        .await;
        let requests = page.requests().len();
        for id in ["uploading", "targeted"] {
            run(
                page,
                &format!("document.querySelector('#{id}').requestSubmit()"),
            )
            .await;
        }
        let submits: Vec<(String, bool)> = page.eval("window.__submits").await.expect("submits");
        assert_eq!(
            submits,
            [
                ("uploading".to_owned(), false),
                ("targeted".to_owned(), false)
            ]
        );
        assert_eq!(navigation_seen(page).await, Vec::<String>::new());
        assert!(posts_since(page, requests).is_empty());
        assert_no_console_error(page);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_that_was_redirected_and_cannot_be_applied_loads_the_address_it_ended_on() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/post").await;
        let requests = page.requests().len();
        page.click("#to-plain-go")
            .await
            .expect("the button is pressed");
        until_at(page, "/plain").await;
        assert_eq!(heading(page).await, "Plain");
        assert!(loaded_whole(page, requests, "/plain"));
        let posts = posts_since(page, requests);
        assert_eq!(posts.len(), 1, "{posts:?}");
        assert_eq!(posts[0].body.as_deref(), Some("text=mine"));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_that_was_not_redirected_is_applied_whatever_its_status() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/post").await;
        let requests = page.requests().len();
        page.click("#failing-go")
            .await
            .expect("the button is pressed");
        until_at(page, "/post/fails").await;
        assert_eq!(heading(page).await, "Something went wrong");
        assert_no_document_since(page, requests);
        let posts = posts_since(page, requests);
        assert_eq!(posts.len(), 1, "{posts:?}");
        assert_eq!(posts[0].status, Some(500));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn any_other_answer_reloads_the_page_and_names_its_status() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        open(page, fixture, "/post").await;
        run(
            page,
            "document.querySelector('#plain-text').value = 'typed after the page came'",
        )
        .await;
        let requests = page.requests().len();
        page.click("#plain-go")
            .await
            .expect("the button is pressed");
        page.wait_for(
            "performance.getEntriesByType('navigation')[0].type === 'reload'",
            UNTIL_SHOWN,
        )
        .await
        .expect("the page on screen is reloaded");
        until_live(page).await;

        assert_eq!(at(page).await["path"], "/post");
        assert!(loaded_whole(page, requests, "/post"));
        let posts = posts_since(page, requests);
        assert_eq!(posts.len(), 1, "the form was sent once: {posts:?}");
        let console = page.console();
        assert!(
            console
                .iter()
                .any(|line| line.level == "warning" && line.text.contains("its status is 200")),
            "{console:?}"
        );
    })
    .await;
}

/// What a form's answer leaves on the page: the address, the heading and the retry field.
async fn state_after(page: &Page, button: &str) -> Value {
    page.click(button).await.expect("the button is pressed");
    page.wait_for(
        "document.documentElement.getAttribute('data-navigation') !== 'pending' && \
         document.readyState === 'complete' && location.pathname !== '/post'",
        UNTIL_SHOWN,
    )
    .await
    .expect("the answer is shown");
    page.eval(
        "({ path: location.pathname, search: location.search, \
         heading: document.querySelector('h1').textContent, \
         field: document.querySelector('#retry-text')?.value ?? null })",
    )
    .await
    .expect("the page is read")
}

#[tokio::test(flavor = "multi_thread")]
async fn the_forms_end_in_the_same_state_with_scripting_off() {
    in_the_browser(async |page: &Page, fixture: &Fixture| {
        let mut plain = Vec::new();
        page.scripting(false).await.expect("scripting off");
        for button in ["#redirecting-go", "#erroring-go"] {
            page.goto(&fixture.url("/post")).await.expect("loads");
            plain.push(state_after(page, button).await);
        }

        page.scripting(true).await.expect("scripting on");
        let mut navigated = Vec::new();
        for button in ["#redirecting-go", "#erroring-go"] {
            open(page, fixture, "/post").await;
            navigated.push(state_after(page, button).await);
        }
        assert_eq!(navigated, plain);
        assert_eq!(plain[0]["path"], "/second");
        assert_eq!(plain[1]["field"], "what the server rendered");
    })
    .await;
}
