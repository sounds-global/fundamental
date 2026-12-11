//! An island that navigates from code.

use fundamental::web::prelude::*;
use fundamental::web::{HistoryEntry, navigate};

/// A list of commands: each button calls [`navigate`] with an address and a kind of entry. The
/// last one is given the address of another origin by the page, which a test cannot spell here.
#[island]
pub fn Commands(elsewhere: String) -> impl IntoView {
    view! {
        <button id="push" on:click=move |_| navigate("/second?from=code", HistoryEntry::Push)>
            "Push"
        </button>
        <button id="replace" on:click=move |_| navigate("/second?from=code", HistoryEntry::Replace)>
            "Replace"
        </button>
        <button id="script" on:click=move |_| navigate("javascript:window.__ran = true", HistoryEntry::Push)>
            "Script"
        </button>
        <button id="elsewhere" on:click={
            let elsewhere = elsewhere.clone();
            move |_| navigate(&elsewhere, HistoryEntry::Push)
        }>"Elsewhere"</button>
    }
}
