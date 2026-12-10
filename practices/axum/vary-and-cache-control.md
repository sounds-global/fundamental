# Vary and Cache-Control on a response

A cache between the reader and the app (a CDN, a proxy, the browser) keys what it stores on the
method and the address, plus every request header the response names in `Vary`. A response whose
body or headers depend on a request header must name it, or the cache hands one reader's answer to
another. `Cache-Control` says who may store it at all.

It sits with the axum notes because every response leaves through the axum backend, which is where
the headers the router recorded are written out and the `Vary` lines merged.

## Use

- Record headers on the request's context; the router puts them on the response, on the error arm
  too, so a refusal carries them as well as a success.
  - `ctx.set_response_header("vary", "cookie, sec-fetch-mode")` **appends** a `Vary` line. Each
    layer names what it read; several lines are merged and repeated values dropped where the
    response leaves through the axum backend.
  - `ctx.response_headers().replace("cache-control", …)` sets the one `Cache-Control`. A recorded
    `Cache-Control` replaces the router's.
- Vary on a header on **every** answer of the address it changes, refusals and redirects included:
  a cache that stored the unvaried refusal would serve it to the request that should have passed.
- Keep a response out of shared caches with `private` (the reader's own browser may keep it,
  `no-cache` makes it ask again) or out of every cache with `no-store`. A personal or refused page
  is `no-store`.
- A response that differs by a request header a cache must not mix varies on that header, and is
  never `public` when the header was sent: a `Cache-Control` that would let a shared cache store
  it, or none at all, becomes `private, no-cache`. The navigation request header is one such
  header.

```rust
// In a middleware or handler: what this answer depends on, and who may keep it.
ctx.set_response_header("vary", "cookie");
ctx.response_headers().replace("cache-control", "private, no-cache");
```

## Avoid

- Replacing `Vary` (`with_replaced_header("vary", …)`): it drops what another layer said the
  response varies on.
- Adding `Vary` only on the success path: the refusal at the same address is cached unvaried.
- `public` on a response whose content depends on the principal, a cookie or a request header that
  is not in `Vary`.
- Leaving `Cache-Control` off a response a shared cache must not keep: a `200` without one may
  still be stored heuristically.

## Source

`crates/server/src/router.rs` (`Router::run`, the recorded-header fold),
`crates/server/src/server_response.rs`, `crates/web/src/page/page_policy_guard.rs`,
`crates/api/src/axum_backend.rs` (the `Vary` merge), Fundamental 0.1.0 on axum 0.8.9, checked
2026-12-10; RFC 9111 §4.1 (`Vary`), §5.2.2.7 (`private`), §4.2.2 (heuristic freshness).
