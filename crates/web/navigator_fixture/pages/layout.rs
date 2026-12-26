//! The root layout: the shell, a sidebar with the app's links and an island, beside the content.

use fundamental::web::prelude::*;

use crate::ShellCounter;

/// Every page's shell, with the page as `children`.
pub fn layout(children: impl IntoView + 'static) -> impl IntoView {
    view! {
        <div class="shell">
            <nav aria-label="Sections">
                <a href="/">"Home"</a>
                <a href="/second">"Second"</a>
                <a href="/records/ada">"Ada"</a>
                <a href="/disposal">"Disposal"</a>
                <a href="/long">"Long"</a>
                <a href="/long#end">"The end of long"</a>
                <a href="/nowhere">"Nowhere"</a>
                <a href="/other-build">"Another build"</a>
                <a href="/probe">"Not a page"</a>
                <a href="/second" data-navigation="reload">"Second, loaded"</a>
                <ShellCounter />
                <a href="/slow">"Slow"</a>
            </nav>
            <main>{children}</main>
        </div>
    }
}
