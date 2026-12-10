//! A page is loaded, read, clicked and typed into against the real browser.

use std::time::Duration;

use fundamental_test_browser::Browser;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::spawn;

const PAGE: &str = "data:text/html,<!doctype html><html lang=en><title>t</title>\
<main><h1>Hi</h1><label for=n>Name</label><input id=n>\
<button id=b onclick=\"console.log('pressed '+document.getElementById('n').value)\">Go</button></main>";

#[tokio::test(flavor = "multi_thread")]
async fn a_page_is_driven_and_recorded() {
    let browser = Browser::connect().await.expect("the test browser");
    let page = browser.page().await.expect("a page");
    page.goto(PAGE).await.expect("loads");
    page.type_into("#n", "Ada").await.expect("types");
    page.click("#b").await.expect("clicks");
    page.wait_for("document.activeElement.id === 'b'", Duration::from_secs(5))
        .await
        .expect("the press focused the button");
    let console = page.console();
    assert!(
        console.iter().any(|line| line.text == "pressed Ada"),
        "{console:?}"
    );
    let tree = page.accessibility_tree().await.expect("a tree");
    assert!(
        tree.iter()
            .any(|node| node.role == "textbox" && node.name == "Name")
    );
    assert!(
        tree.iter()
            .any(|node| node.role == "button" && node.name == "Go")
    );
    page.close().await.expect("closes");
}

/// Answers every request on loopback with `404` and an image of another port that refuses.
async fn not_found_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
    let address = listener.local_addr().expect("an address");
    spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = [0_u8; 4096];
            let _ = stream.read(&mut request).await;
            let body =
                "<!doctype html><title>gone</title><img src=\"http://127.0.0.1:9/refused.png\">";
            let answer = format!(
                "HTTP/1.1 404 Not Found\r\ncontent-type: text/html\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    format!("http://{address}/")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_failed_is_recorded_as_failed() {
    let url = not_found_server().await;
    let browser = Browser::connect().await.expect("the test browser");
    let page = browser.page().await.expect("a page");
    page.goto(&url).await.expect("loads");
    let requests = page.requests();
    let document = requests
        .iter()
        .find(|request| request.url == url)
        .expect("the document was requested");
    assert_eq!(document.status, Some(404), "{requests:?}");
    assert!(document.failed(), "{requests:?}");
    let image = requests
        .iter()
        .find(|request| request.url.ends_with("/refused.png"))
        .expect("the image was requested");
    assert_eq!(image.status, None, "{requests:?}");
    assert!(image.failure.is_some(), "{requests:?}");
    assert!(image.failed(), "{requests:?}");
    page.close().await.expect("closes");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_with_scripting_off_runs_none() {
    let browser = Browser::connect().await.expect("the test browser");
    let page = browser.page().await.expect("a page");
    page.scripting(false).await.expect("switches scripting off");
    page.goto("data:text/html,<p id=p>static</p><script>document.getElementById('p').textContent='ran'</script>")
        .await
        .expect("loads");
    let text: String = page
        .eval("document.getElementById('p').textContent")
        .await
        .expect("reads");
    assert_eq!(text, "static");
    page.close().await.expect("closes");
}
