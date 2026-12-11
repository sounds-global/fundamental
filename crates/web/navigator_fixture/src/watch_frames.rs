//! Watching, frame by frame, where a fixture page is scrolled.

use fundamental_test_browser::Page;

use crate::Scroller;

/// Starts writing down, in every frame the page draws from now, its heading and how far down
/// `scroller` is.
///
/// # Panics
/// When the page cannot be read.
pub async fn watch_frames(page: &Page, scroller: &Scroller) {
    let _: bool = page
        .eval(&format!(
            "(() => {{ window.__frames = []; const draw = () => {{ \
               window.__frames.push([document.querySelector('h1')?.textContent ?? '', {}]); \
               requestAnimationFrame(draw); }}; \
             requestAnimationFrame(draw); return true; }})()",
            scroller.offset_script()
        ))
        .await
        .expect("the frames are watched");
}
