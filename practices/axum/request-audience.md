# A person or a program: the request's audience

Some answers depend on who reads them. A person's browser wants a redirect to the sign-in page and
an HTML error page; a program wants a status and the JSON error envelope. This code base decides
that in one place, `Audience`, from the browser's fetch metadata, and every layer that answers
differently asks it.

It sits with the axum notes because every request reaches `Audience` through the axum backend,
which turns the axum `HeaderMap` into the `RequestHeaders` it reads (`neutral_headers`).

## Use

- Ask `Audience::of(&ctx)` (or `Audience::classify(method, headers)` before a context exists) and
  answer `Audience::Navigation` with a redirect or a page, `Audience::Programmatic` with a status.
  `PageAuth`, the language choice and the router's error page all do.
- `Sec-Fetch-Mode` decides, because script cannot set it: `navigate` is a person; any other mode
  is a program. Without fetch metadata only a `GET` whose `Accept` names `text/html` is a person,
  so a client that says nothing fails closed as a program.
- The one exception is the navigator's form post. The navigator sends a form with `fetch`, so its
  mode is `cors` (or `same-origin`), yet a person sent it and the answer must be the browser
  form post's. It counts as a person only when all of these hold: method `POST`, an urlencoded
  form body, the navigation request header (`NAVIGATE_HEADER`, by presence), mode `cors` or
  `same-origin`, and `Sec-Fetch-Site: same-origin`. The last makes the header worthless from
  another site: a cross-site or unsigned request is a program as before.
- A navigator `GET` stays a program, as its mode says: a guard answers it with a status, and the
  navigator turns that into a full page load.
- Audience decides the shape of an answer, never whether it is allowed. The cross-site write
  guard (`guard_cookie_write`) reads `Sec-Fetch-Site` and `Origin` on its own and runs first.

```rust
match Audience::of(&ctx) {
    Audience::Navigation => ctx.redirect(Redirect::see_other(location)?),
    Audience::Programmatic => return Err(AnyError::new(ServerError::unauthenticated())),
}
```

## Avoid

- Reading `Sec-Fetch-Mode` or `Accept` in a layer of its own: two classifications drift, and a
  person gets JSON from one layer and a page from the next.
- Honouring the navigation request header without `Sec-Fetch-Site: same-origin`: any page can
  send the header with `fetch`, and the header would then pick the answer for another site.
- Treating a programmatic request as a person because it asked for HTML: `Accept` is set by
  script, the fetch mode is not.

## Source

`crates/server/src/audience.rs`, `crates/server/src/page_auth.rs`,
`crates/server/src/router.rs` (`Router::error_page_request`),
`crates/server/src/cookie_write_guard.rs`, `crates/api/src/axum_backend.rs` (`neutral_headers`),
Fundamental 0.1.0 on axum 0.8.9, checked 2026-12-10; Fetch Metadata Request Headers, W3C Working
Draft of 21 September 2026, `Sec-Fetch-Mode` and `Sec-Fetch-Site`, checked 2026-12-10; Fetch
Living Standard, snapshot of 8 December 2026 (commit 17f00b7), §5.4 the `Request` constructor: a
request made from a URL string falls back to mode `cors`, checked 2026-12-10.
