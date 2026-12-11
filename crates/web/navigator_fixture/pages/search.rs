//! The page at `/search`: a `GET` form for each case the navigator takes or leaves to the
//! browser. Every one goes to `/filtered`, which shows its query string, unless it says
//! otherwise.

use fundamental::web::prelude::*;

/// The page at `/search`, titled "Search".
///
/// - `#plain`: one text field and a button; sent by Enter or by the button.
/// - `#buttons`: a text field and two named submit buttons (`#by-title`, `#by-date`), and a third
///   (`#elsewhere`) whose `formaction` sends the form to `/second`.
/// - `#required`: a required field, empty.
/// - `#targeted`: a form with `target="_blank"`.
/// - `#foreign`: a form whose action is on another origin.
/// - `#posted`: a multipart `POST` form, which only the browser sends.
/// - `#directed`: a field with a `dirname`, which only the browser can send.
/// - `#pictured`: an image button (`#pictured-go`), whose click position only the browser sends.
/// - `#dialog`: a closed `<dialog>` holding a `GET` form (`#in-dialog`) and a form with
///   `method="dialog"` (`#closer`).
pub fn page() -> impl IntoView {
    view! {
        <h1>"Search"</h1>
        <form id="plain" method="get" action="/filtered">
            <input id="plain-q" type="text" name="q" />
            <button id="plain-go" type="submit">"Search"</button>
        </form>
        <form id="buttons" method="get" action="/filtered">
            <input id="buttons-q" type="text" name="q" value="rust" />
            <button id="by-title" type="submit" name="sort" value="title">"By title"</button>
            <button id="by-date" type="submit" name="order" value="date">"By date"</button>
            <button id="elsewhere" type="submit" name="sort" value="other" formaction="/second">
                "Elsewhere"
            </button>
        </form>
        <form id="required" method="get" action="/filtered">
            <input id="required-q" type="text" name="q" required />
            <button id="required-go" type="submit">"Search"</button>
        </form>
        <form id="targeted" method="get" action="/filtered" target="_blank">
            <input id="targeted-q" type="text" name="q" value="x" />
            <button id="targeted-go" type="submit">"Search"</button>
        </form>
        <form id="foreign" method="get" action="http://foreign.invalid/">
            <input id="foreign-q" type="text" name="q" value="x" />
            <button id="foreign-go" type="submit">"Search"</button>
        </form>
        <form id="posted" method="post" action="/filtered" enctype="multipart/form-data">
            <input id="posted-q" type="text" name="q" value="x" />
            <button id="posted-go" type="submit">"Send"</button>
        </form>
        <form id="directed" method="get" action="/filtered">
            <input id="directed-q" type="text" name="q" value="x" dirname="q.dir" />
            <button id="directed-go" type="submit">"Search"</button>
        </form>
        <form id="pictured" method="get" action="/filtered">
            <input id="pictured-q" type="text" name="q" value="x" />
            <input id="pictured-go" type="image" name="go" alt="Search" />
        </form>
        <dialog id="dialog">
            <form id="in-dialog" method="get" action="/filtered">
                <input id="in-dialog-q" type="text" name="q" value="dialog" />
                <button id="in-dialog-go" type="submit">"Search"</button>
            </form>
            <form id="closer" method="dialog">
                <button id="closer-go" type="submit">"Close"</button>
            </form>
        </dialog>
    }
}
