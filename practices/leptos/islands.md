# Islands: where an `#[island]` lives

A web app built by `fun` hydrates in the browser from its islands crate, `apps/<app>/islands`. That
crate is only the wasm entry: it links the crates it depends on (`use domain_shop as _;`) and
exports `hydrate()`. It holds no island itself, and the app crate does not depend on it, so a page
cannot name anything written there.

## Use

- Write an `#[island]` in a crate the islands crate uses: the domain crate by default. The page in
  `apps/<app>/pages/` imports it from that crate and renders it; the browser bundle finds it
  through the islands crate's link.
- The crate holding an island needs three things:
  - a direct `leptos` dependency with the `islands` feature;
  - an `ssr` feature, under which the island renders to HTML;
  - a `hydrate` feature, under which `#[island]` emits the browser's hydration entry for that
    island.
- `fun` turns on neither feature. Add the crate's `ssr` to the app crate's `ssr` and its
  `hydrate` to the islands crate's `hydrate`, after what `fun` wrote there:

```toml
# domain/Cargo.toml
[dependencies]
leptos = { version = "0.8", default-features = false, features = ["islands"] }

[features]
ssr = ["leptos/ssr"]
hydrate = ["leptos/hydrate"]

# apps/<app>/Cargo.toml: add the domain's `ssr` to the list `fun` wrote
ssr = [..., "leptos/ssr", "<domain_crate>/ssr"]

# apps/<app>/islands/Cargo.toml
hydrate = ["fundamental/web-hydrate", "dep:leptos", "leptos/hydrate", "dep:wasm-bindgen", "<domain_crate>/hydrate"]
```

```rust
// domain/src/counter.rs
use leptos::prelude::*;

#[island]
pub fn Counter() -> impl IntoView {
    let (count, set) = signal(0);
    view! { <button on:click=move |_| set.update(|n| *n += 1)>{move || count.get()}</button> }
}
```

## Avoid

- Writing an island in `pages/` or on `page` itself: pages are server-only, so the browser bundle
  never sees it.
- Writing an island in `apps/<app>/islands`: the app's pages cannot reach it.
- Leaving out `ssr` or `hydrate` in the island's crate: `#[island]` expands differently under each,
  and the features of the crate it is written in are the ones that decide it.

## Source

`cli/src/commands/new/generate/islands_templates.rs` (`islands_cargo_toml`, the islands crate
`fun` writes) and `cli/src/commands/new/generate/templates.rs` (`web_app_cargo_toml`, the app
crate's features) with Leptos 0.8, and the Leptos book, "Islands"
(<https://book.leptos.dev/islands.html>), checked 2026-12-11.
