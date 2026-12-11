//! The root layout: the shell, a sidebar with the app's sections and an island, beside the
//! content.

use fundamental::web::prelude::*;

use crate::ShellCounter;

/// Every page's shell, with the page as `children`.
pub fn layout(children: impl IntoView + 'static) -> impl IntoView {
    view! {
        <div class="shell">
            <nav aria-label="Sections">
                <a href="/">"Home"</a>
                <a href="/second">"Second"</a>
                <a href="/people/ada">"People"</a>
                <a href="/teams/acme">"Teams"</a>
                <a href="/links">"Links"</a>
                <a href="/records/ada">"Records"</a>
                <a href="/disposal">"Disposal"</a>
                <ShellCounter />
            </nav>
            <main>{children}</main>
        </div>
    }
}
