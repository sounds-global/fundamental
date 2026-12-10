# SSR stream modes: out of order for a page load, in order for a whole document

`crates/web` renders a page with tachys's `RenderHtml` streams under a root `Owner` that holds an
`SsrSharedContext`. Which stream it asks for decides what the browser must do to put the page
together.

## Use

- **Out of order** (`view.to_html_stream_out_of_order()`) for a page load: the shell goes first
  with each `<Suspense/>` fallback in place; a resolved fragment follows later in a `<template>`
  with a small `<script>` that swaps it in. Serialised resource data for hydration is not in that
  stream: it comes from `shared.pending_data()` and is sent as `<script nonce="…">` chunks after
  the HTML (`__RESOLVED_RESOURCES`), so every script carries the CSP nonce.
- **In order** (`view.to_html_stream_in_order()`) when the document must arrive whole: rendering
  stops at each `<Suspense/>` until its resources resolve and writes the resolved content in place.
  No fallback, no swap script. Collect the stream to one string and send it once; leave out
  `pending_data()` and nothing serialised is sent.
- **Blocking resources** (`Resource::new_blocking`) in either mode: drain
  `shared.await_deferred()` before taking the first chunk, so the status, title and head a
  blocking query sets are settled before anything is sent, and a refusal can still be answered.
- Pick the mode before the view is rendered: it is a method on the view, not a later switch.

```rust
let html = owner.with(|| {
    let view = view_fn();
    if whole { view.to_html_stream_in_order() } else { view.to_html_stream_out_of_order() }
});
while let Some(wait) = shared.await_deferred() { wait.await; }
// out of order: chain html, then shared.pending_data() as nonce'd scripts
// in order:     html.collect::<String>().await, no pending_data()
```

## Avoid

- Dropping the `Owner` before the stream is finished: the resources under it are disposed and
  their `<Suspense/>` never resolves. Keep it alive until the last chunk (drop it in a final
  stream step, or after `collect`).
- Taking the first chunk before blocking resources are drained: the head and status go out
  before the page set them.
- Expecting `SsrMode::InOrder`-style behaviour from a route option: this code base does not use
  `leptos_axum`'s route modes; it chooses the stream per request in `render_page_stream.rs`.

## Source

`crates/web/src/render_page_stream.rs` with tachys 0.2.18 / Leptos 0.8, and the Leptos book,
"Async Rendering and SSR 'Modes'" (<https://book.leptos.dev/ssr/23_ssr_modes.html>), checked
2026-12-10.
