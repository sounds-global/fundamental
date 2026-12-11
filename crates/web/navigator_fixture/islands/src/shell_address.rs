//! The shell's island that reads the address of the page on screen.

use fundamental::web::current_address;
use fundamental::web::prelude::*;

/// A menu in the sidebar that shows the page's address and closes whenever the address changes.
#[island]
pub fn ShellAddress() -> impl IntoView {
    let address = current_address();
    let (open, set_open) = signal(false);
    Effect::new(move |_| {
        address.track();
        set_open.set(false);
    });
    view! {
        <span class="shell-address">{move || address.get()}</span>
        <button class="shell-menu" on:click=move |_| set_open.update(|open| *open = !*open)>
            "Menu"
        </button>
        <ul class="shell-menu-items" hidden=move || !open.get()>
            <li>"Items"</li>
        </ul>
    }
}
