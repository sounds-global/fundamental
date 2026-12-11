//! The page at `/commands`: an island whose buttons navigate from code.

use fundamental::web::PageContext;
use fundamental::web::prelude::*;

use crate::Commands;

/// The page at `/commands`.
pub fn page() -> impl IntoView {
    expect_context::<PageContext>().set_title("Commands");
    view! {
        <h1>"Commands"</h1>
        <Commands elsewhere="http://foreign.invalid/".to_owned() />
    }
}
