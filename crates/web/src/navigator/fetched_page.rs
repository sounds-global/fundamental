use js_sys::{Array, JsString, Promise};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, future_to_promise};
use web_sys::{
    Document, DomParser, Headers, Request, RequestInit, Response, SupportedType, Url, Window,
};

use super::navigation_error::{NavigationError, told};
use crate::navigation_render::BUILD_META;

/// The request header that asks a server for a navigation render. A static host passes it by.
const NAVIGATE_HEADER: &str = "Fundamental-Navigate";

/// A page fetched for a navigation: where it was answered from, and its document, parsed and
/// not yet on screen.
pub(crate) struct FetchedPage {
    /// The address that answered, after any redirect, without a fragment.
    pub(crate) url: String,
    /// The status it answered.
    pub(crate) status: u16,
    /// The answer, parsed as a document of its own: nothing in it has run or loaded.
    pub(crate) document: Document,
}

impl FetchedPage {
    /// Starts fetching the page at `url`, as a navigation render where a server answers.
    ///
    /// The promise never rejects, so one nobody waits for (a prefetch that was not followed)
    /// says nothing in the console: it resolves to the answer's address, status, content type
    /// and text, or to the one sentence that says why there is none.
    pub(crate) fn start(window: &Window, url: &str) -> Promise {
        let window = window.clone();
        let url = url.to_owned();
        future_to_promise(async move {
            Ok(match answer(&window, &url).await {
                Ok(parts) => parts.into(),
                Err(error) => JsString::from(told(&error)).into(),
            })
        })
    }

    /// Waits for a fetch [`start`](Self::start)ed earlier and reads its answer as a page of
    /// this app's, on `origin` and of the build `on_screen`.
    ///
    /// # Errors
    /// [`NavigationError::Fetch`] when there is no answer; [`NavigationError::OtherOrigin`]
    /// when a redirect left the origin; [`NavigationError::Answer`] for a status other than
    /// success or `404`; [`NavigationError::NotHtml`]; and [`NavigationError::OtherBuild`]
    /// when the document names another build, or none.
    pub(crate) async fn read(
        fetching: Promise,
        origin: &str,
        on_screen: &str,
    ) -> Result<Self, NavigationError> {
        let settled = JsFuture::from(fetching)
            .await
            .map_err(|error| NavigationError::Fetch(told(&error)))?;
        let Some(parts) = settled.dyn_ref::<Array>() else {
            return Err(NavigationError::Fetch(
                settled.as_string().unwrap_or_else(|| told(&settled)),
            ));
        };
        let url = parts.get(0).as_string().unwrap_or_default();
        let status: u16 = parts
            .get(1)
            .as_string()
            .and_then(|status| status.parse().ok())
            .unwrap_or_default();
        let content_type = parts.get(2).as_string().unwrap_or_default();
        let html = parts.get(3).as_string().unwrap_or_default();
        let answered_on = Url::new(&url).map(|url| url.origin()).unwrap_or_default();
        if answered_on != origin {
            return Err(NavigationError::OtherOrigin { url });
        }
        if !(200..300).contains(&status) && status != 404 {
            return Err(NavigationError::Answer { status });
        }
        if !content_type
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("text/html")
        {
            return Err(NavigationError::NotHtml { content_type });
        }
        let document = DomParser::new()
            .and_then(|parser| parser.parse_from_string(&html, SupportedType::TextHtml))
            .map_err(|error| NavigationError::Dom(told(&error)))?;
        let incoming = Self::build_of(&document);
        if incoming.as_deref() != Some(on_screen) {
            return Err(NavigationError::OtherBuild {
                on_screen: on_screen.to_owned(),
                incoming: incoming.unwrap_or_else(|| "none".to_owned()),
            });
        }
        Ok(Self {
            url,
            status,
            document,
        })
    }

    /// The build `document` names in its head, when it names one.
    pub(crate) fn build_of(document: &Document) -> Option<String> {
        document
            .query_selector(&format!("meta[name=\"{BUILD_META}\"]"))
            .ok()
            .flatten()?
            .get_attribute("content")
    }
}

/// Fetches `url` and answers its address, status, content type and text, in that order.
async fn answer(window: &Window, url: &str) -> Result<Array, JsValue> {
    let headers = Headers::new()?;
    headers.set(NAVIGATE_HEADER, "1")?;
    headers.set("Accept", "text/html")?;
    let init = RequestInit::new();
    init.set_method("GET");
    init.set_headers(&headers);
    let request = Request::new_with_str_and_init(url, &init)?;
    let response: Response = JsFuture::from(window.fetch_with_request(&request))
        .await?
        .dyn_into()?;
    let content_type = response.headers().get("content-type")?.unwrap_or_default();
    let text = JsFuture::from(response.text()?).await?;
    Ok(Array::of4(
        &response.url().into(),
        &response.status().to_string().into(),
        &content_type.into(),
        &text,
    ))
}
