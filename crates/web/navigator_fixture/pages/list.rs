//! The page at `/list`: a long list with a filter link and a text field, the page a query-only
//! change patches in place.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

use crate::{PageCounter, ShellSection};

/// How many items the unfiltered list holds: enough for the page to scroll far down.
const ITEMS: usize = 1000;

/// The value the filtered answer gives the text field, and the text it gives the text area.
const FILTERED_VALUE: &str = "from the answer";
const FILTERED_TEXT: &str = "Notes of the filtered list";

/// The page at `/list`, titled "List".
///
/// With the query string `filter=short` it lists the first half of the items only, and its
/// filter link is the link that clears the filter; without, it lists every item and holds the
/// link that filters. Its text field and its text area hold nothing without the filter and, with
/// it, a value and a text of their own: what the answer says, which a person's typing must
/// outlast.
/// The `PageCounter` island has the same props whatever the query string says; the
/// `ShellSection` island, which names the filter, has other props with each.
pub fn page() -> impl IntoView {
    let context = expect_context::<PageContext>();
    context.set_title("List");
    let query = context.query_raw().to_owned();
    let short = query.split('&').any(|pair| pair == "filter=short");
    let items = (1..=ITEMS)
        .filter(|item| !short || *item <= ITEMS / 2)
        .map(|item| view! { <li>{format!("Item {item}")}</li> })
        .collect_view();
    let filter = if short {
        view! { <a id="clear" href="/list">"Show every item"</a> }.into_any()
    } else {
        view! { <a id="filter" href="/list?filter=short">"Show the first half"</a> }.into_any()
    };
    let again = format!("/list?{query}");
    let field_value = if short { FILTERED_VALUE } else { "" };
    let field_text = if short { FILTERED_TEXT } else { "" };
    view! {
        <h1>"List"</h1>
        <p class="filters">{filter}</p>
        <p class="filters"><a id="again" href=again>"Show this again"</a></p>
        <label>"Search " <input id="search" type="text" name="q" value=field_value /></label>
        <label>"Notes " <textarea id="notes" name="notes">{field_text}</textarea></label>
        <p>"Query: " <code class="query">{query}</code></p>
        <PageCounter />
        <ShellSection section=(if short { "short" } else { "every" }).to_owned() />
        <ul class="items">{items}</ul>
    }
}
