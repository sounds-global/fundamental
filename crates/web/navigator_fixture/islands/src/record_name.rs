//! A record's name, as an island that loads it with a resource.

use fundamental::web::prelude::*;

use crate::name_resource::name_resource;

/// The name of the record `record`, loaded by a resource.
///
/// On the server the resource reads the name itself, and its value is serialised into the
/// page. In the browser it is the island's own: the value serialised for it, or the server's
/// answer at `/names/<record>`.
///
/// The island shows the name only once it is alive, from an effect, so what a person sees is
/// the value the island's resource holds, never the server's markup.
#[island]
pub fn RecordName(record: String) -> impl IntoView {
    let name = name_resource(record);
    let (shown, set_shown) = signal(String::from("Loading…"));
    Effect::new(move |_| {
        if let Some(name) = name.get() {
            set_shown.set(name);
        }
    });
    view! { <p class="record-name">{shown}</p> }
}
