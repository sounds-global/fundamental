//! A fixture page longer than any window or pane it is shown in, in sections, with links to its
//! sections at its start and a link at its end.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

use crate::SCROLL_STYLESHEET_PATH;

/// How many sections a long page holds.
const SECTIONS: usize = 4;

/// How many lines each section holds: enough for the page to scroll a window or a pane far down.
const LINES: usize = 20;

/// A fragment holding markup, percent-encoded as a browser writes it in an address: an image
/// whose error handler marks the window, were the fragment ever put into the page as HTML.
const MARKUP_FRAGMENT: &str = "%3Cimg%20src%3Dx%20onerror%3D%22window.__ran%3Dtrue%22%3E";

/// A fragment holding a selector, percent-encoded: `#onward`, which names the page's last link
/// were the fragment ever read as a selector, and no element by its id.
const SELECTOR_FRAGMENT: &str = "%23onward";

/// A page titled and headed `title`, which links `/scroll.css` and holds [`SECTIONS`] sections,
/// `#part-1` to `#part-4`, each a heading and [`LINES`] paragraphs naming the page and their
/// number, then the link `#onward` to `onward`, reading `text`: the link a test scrolls down to
/// and follows.
///
/// Above the sections, links to fragments: `#to-here` to `#part-3` of this page; to `onward`'s
/// `#part-3` (`#to-there`); and to fragments of `onward` that name no element by its id
/// (`#to-nowhere`), hold markup (`#to-markup`) and hold a selector (`#to-selector`).
pub(crate) fn long_page(
    title: &'static str,
    onward: &'static str,
    text: &'static str,
) -> impl IntoView {
    let ctx = expect_context::<PageContext>();
    ctx.set_title(title);
    ctx.add_link("stylesheet", SCROLL_STYLESHEET_PATH);
    let sections = (1..=SECTIONS)
        .map(|section| {
            let lines = (1..=LINES)
                .map(|line| {
                    let line = (section - 1) * LINES + line;
                    view! { <p>{format!("{title}, line {line}")}</p> }
                })
                .collect_view();
            view! {
                <section>
                    <h2 id=format!("part-{section}")>{format!("Part {section}")}</h2>
                    {lines}
                </section>
            }
        })
        .collect_view();
    view! {
        <h1>{title}</h1>
        <ul class="fragments">
            <li><a id="to-here" href="#part-3">"Part 3 of this page"</a></li>
            <li><a id="to-there" href=format!("{onward}#part-3")>"Part 3 of the other page"</a></li>
            <li><a id="to-nowhere" href=format!("{onward}#nowhere")>"A part that is not there"</a></li>
            <li><a id="to-markup" href=format!("{onward}#{MARKUP_FRAGMENT}")>"A part named in markup"</a></li>
            <li><a id="to-selector" href=format!("{onward}#{SELECTOR_FRAGMENT}")>"A part named by a selector"</a></li>
        </ul>
        {sections}
        <a id="onward" href=onward>{text}</a>
    }
}
