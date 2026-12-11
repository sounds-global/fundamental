//! The page at `/post`: a `POST` form for each case the navigator takes or leaves to the
//! browser, and the answers its actions give (`src/routes.rs`).

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

/// The page at `/post`, titled "Post".
///
/// - `#redirecting`: a field and a button (`#redirecting-go`, named `send`) sent to
///   `/post/redirect`, which redirects to `/second?from=post`; and a button (`#redirecting-get`)
///   whose `formmethod` makes it a `GET` of `/filtered`.
/// - `#searching`: a `GET` form, with a button (`#searching-post`) whose `formmethod` makes it a
///   `POST` to `/post/redirect`.
/// - `#erroring`: sent to `/post/errors`, which refuses it; the error page shows the form again.
/// - `#failing`: sent to `/post/fails`, which fails with a `500`.
/// - `#plain`: sent to `/post/plain`, which answers with JSON, no navigation render.
/// - `#to-plain`: sent to `/post/to-plain`, which redirects to a page that is no navigation
///   render.
/// - `#uploading`: a multipart form with a file field, which only the browser sends.
/// - `#targeted`: a form with `target="_blank"`.
/// - `#signing-out`: sent to `/sign-out`, which ends the session and redirects back here; beside
///   it a link (`#to-guarded`) to `/guarded`, which only a signed-in reader sees.
pub fn page() -> impl IntoView {
    expect_context::<PageContext>().set_title("Post");
    view! {
        <h1>"Post"</h1>
        <form id="redirecting" method="post" action="/post/redirect">
            <input id="redirecting-text" type="text" name="text" value="milk" />
            <button id="redirecting-go" type="submit" name="send" value="yes">"Save"</button>
            <button
                id="redirecting-get"
                type="submit"
                name="send"
                value="get"
                formmethod="get"
                formaction="/filtered"
            >
                "Look up"
            </button>
        </form>
        <form id="searching" method="get" action="/filtered">
            <input id="searching-q" type="text" name="q" value="milk" />
            <button
                id="searching-post"
                type="submit"
                formmethod="post"
                formaction="/post/redirect"
            >
                "Save"
            </button>
        </form>
        <form id="erroring" method="post" action="/post/errors">
            <input id="erroring-text" type="text" name="text" value="mine" />
            <button id="erroring-go" type="submit">"Save"</button>
        </form>
        <form id="failing" method="post" action="/post/fails">
            <input id="failing-text" type="text" name="text" value="mine" />
            <button id="failing-go" type="submit">"Save"</button>
        </form>
        <form id="plain" method="post" action="/post/plain">
            <input id="plain-text" type="text" name="text" value="mine" />
            <button id="plain-go" type="submit">"Save"</button>
        </form>
        <form id="to-plain" method="post" action="/post/to-plain">
            <input id="to-plain-text" type="text" name="text" value="mine" />
            <button id="to-plain-go" type="submit">"Save"</button>
        </form>
        <form id="uploading" method="post" action="/post/redirect" enctype="multipart/form-data">
            <input id="uploading-file" type="file" name="file" />
            <button id="uploading-go" type="submit">"Upload"</button>
        </form>
        <form id="targeted" method="post" action="/post/redirect" target="_blank">
            <input id="targeted-text" type="text" name="text" value="mine" />
            <button id="targeted-go" type="submit">"Save"</button>
        </form>
        <form id="signing-out" method="post" action="/sign-out">
            <button id="signing-out-go" type="submit">"Sign out"</button>
        </form>
        <a id="to-guarded" href="/guarded">"Guarded"</a>
    }
}
