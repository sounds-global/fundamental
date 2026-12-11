//! A fixture page longer than any window or pane it is shown in, with a link at its end.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

use crate::SCROLL_STYLESHEET_PATH;

/// How many lines a long page holds: enough to scroll a window or a pane far down.
const LINES: usize = 80;

/// A page titled and headed `title`, which links `/scroll.css` and holds [`LINES`] paragraphs,
/// each naming it and its number, then the link `#onward` to `onward`, reading `text`: the link a
/// test scrolls down to and follows.
pub(crate) fn long_page(
    title: &'static str,
    onward: &'static str,
    text: &'static str,
) -> impl IntoView {
    let ctx = expect_context::<PageContext>();
    ctx.set_title(title);
    ctx.add_link("stylesheet", SCROLL_STYLESHEET_PATH);
    let lines = (1..=LINES)
        .map(|line| view! { <p>{format!("{title}, line {line}")}</p> })
        .collect_view();
    view! {
        <h1>{title}</h1>
        {lines}
        <a id="onward" href=onward>{text}</a>
    }
}
