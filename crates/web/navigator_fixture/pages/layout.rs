//! The root layout: the shell, a top bar and a sidebar beside the content.
//!
//! What in it depends on the page is rendered on the server from the request's address, as an
//! app's shell renders it: the sidebar's active link, the breadcrumb and the count in the top
//! bar, and the people's sub-menu, which shows while a person's page is open.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

use crate::ShellCounter;

/// Every page's shell, with the page as `children`.
pub fn layout(children: impl IntoView + 'static) -> impl IntoView {
    let address = address(&expect_context::<PageContext>());
    let section = section(&address);
    let depth = address
        .split('/')
        .filter(|segment| !segment.is_empty())
        .count();
    let link = move |name: &'static str, href: &'static str| {
        let current = (section == Some(name)).then_some("page");
        view! { <a href=href aria-current=current>{name}</a> }
    };
    view! {
        <div class="shell">
            <header>
                <ol class="breadcrumb">
                    <li>"Home"</li>
                    {section
                        .filter(|name| *name != "Home")
                        .map(|name| view! { <li>{name}</li> })}
                </ol>
                <span class="count">{depth}</span>
            </header>
            <nav aria-label="Sections">
                {link("Home", "/")}
                {link("Second", "/second")}
                {link("People", "/people/ada")}
                // The sub-menu's links are bare `<a>` siblings of the section links, so its
                // items share their tag with the links around them.
                {(section == Some("People"))
                    .then(|| {
                        view! {
                            <a class="sub-menu" href="/people/ada">"Ada"</a>
                            <a class="sub-menu" href="/people/grace">"Grace"</a>
                        }
                    })}
                // A link whose text depends on the page: its badge shows the count.
                <a class="inbox" href="/inbox">"Inbox " <span class="badge">{depth}</span></a>
                {link("Teams", "/teams/acme")}
                {link("Links", "/links")}
                <ShellCounter />
            </nav>
            <main>{children}</main>
        </div>
    }
}

/// The path the page is answered at: its route's template with each capture filled in, or
/// empty for a page no route answered.
fn address(page: &PageContext) -> String {
    let Some(template) = page.route_template() else {
        return String::new();
    };
    template
        .split('/')
        .map(|segment| {
            segment
                .strip_prefix('{')
                .and_then(|rest| rest.strip_suffix('}'))
                .and_then(|name| page.param(name))
                .unwrap_or(segment)
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The name of the section `address` belongs to, if it belongs to one.
fn section(address: &str) -> Option<&'static str> {
    [
        ("/", "Home"),
        ("/second", "Second"),
        ("/people", "People"),
        ("/teams", "Teams"),
        ("/links", "Links"),
    ]
    .into_iter()
    .find(|(under, _)| {
        address == *under
            || (*under != "/"
                && address
                    .strip_prefix(under)
                    .is_some_and(|rest| rest.starts_with('/')))
    })
    .map(|(_, name)| name)
}
