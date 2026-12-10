//! A record's name, as an island that loads it with a resource.

use fundamental::web::prelude::*;

/// The name of the record `record`, which the fixture's record pages show and the server
/// answers at `/names/<record>`; `None` for a record the fixture does not have.
#[must_use]
pub fn record_name(record: &str) -> Option<&'static str> {
    match record {
        "ada" => Some("Ada Lovelace"),
        "grace" => Some("Grace Hopper"),
        _ => None,
    }
}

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
    let name = Resource::new(move || record.clone(), load_name);
    let (shown, set_shown) = signal(String::from("Loading…"));
    Effect::new(move |_| {
        if let Some(name) = name.get() {
            set_shown.set(name);
        }
    });
    view! { <p class="record-name">{shown}</p> }
}

/// The name of the record `record`, as [`RecordName`] loads it, in an island the bundle does not
/// carry: compiled for the server only.
///
/// It stands for an island of the first page that never came to life (its bundle is from
/// another build, or its hydration failed), so the value serialised for it stays unread and
/// the browser's count of serialised data falls behind the server's.
#[cfg(not(feature = "hydrate"))]
#[island]
pub fn UnbundledRecordName(record: String) -> impl IntoView {
    let name = Resource::new(move || record.clone(), load_name);
    view! {
        <Suspense>
            <p class="unbundled-record-name">{move || Suspend::new(async move { name.await })}</p>
        </Suspense>
    }
}

/// The server's own reading of the name.
#[cfg(not(feature = "hydrate"))]
async fn load_name(record: String) -> String {
    record_name(&record).unwrap_or("Unknown").to_owned()
}

/// The browser's: a request for `/names/<record>`, answered with the name as JSON.
#[cfg(feature = "hydrate")]
fn load_name(record: String) -> send_wrapper::SendWrapper<impl Future<Output = String>> {
    send_wrapper::SendWrapper::new(async move {
        fetch_name(&record)
            .await
            .unwrap_or_else(|error| format!("Failed: {error:?}"))
    })
}

/// Asks the server for the name of `record`.
#[cfg(feature = "hydrate")]
async fn fetch_name(record: &str) -> Result<String, wasm_bindgen::JsValue> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window().ok_or("no window")?;
    let response: web_sys::Response =
        JsFuture::from(window.fetch_with_str(&format!("/names/{record}")))
            .await?
            .dyn_into()?;
    let text = JsFuture::from(response.text()?).await?;
    let text = text.as_string().ok_or("a body that is not text")?;
    serde_json::from_str(&text).map_err(|error| error.to_string().into())
}
