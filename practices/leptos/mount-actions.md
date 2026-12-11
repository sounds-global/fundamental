# `mount_actions!`: naming an action marker

`fundamental::mount_actions! { … }` lists the actions a surface serves. On the server it mounts
each marker; in a web crate it also writes a client stub and a hook for each one inside a
generated `actions` module, and reaches the marker from there through `super::`.

## Use

- Import each marker by name at the crate root, then list it by its bare name:

```rust
use domain_acme::CreateInvoice;

fundamental::mount_actions! { CreateInvoice }
```

- The stub is then `actions::create_invoice` and the hook `actions::use_create_invoice()`, the
  call an island makes: `actions::create_invoice(req).await`.
- Write this one form in every crate that holds the list (API, web, native): an API app can gain a
  web surface later, and its list must still compile then.
- Two markers with the same name from two crates cannot both be imported bare; list them under
  module paths the crate declares itself, or rename one in its own crate.

## Avoid

- Listing a marker by its crate path (`mount_actions! { domain_acme::CreateInvoice }`) in a web
  crate: the stub reaches it as `super::domain_acme::CreateInvoice`, which does not resolve, and
  the build fails inside the macro. It builds in an API crate, which writes no stubs, so the fault
  stays hidden until a web surface is added.
- Printing or writing a crate-qualified entry for a developer to paste: what `fun` prints must
  compile in the app it is printed for.

## Source

`crates/macros/src/attr/mount_actions.rs` (`render_actions`: each stub's marker path is
`super::` once per module level, then the listed path; `hook_name`), and the client test
`crates/web/tests/mount_actions_client.rs`, read at fundamental 0.1.0 with Leptos 0.8; checked
2026-12-11.
