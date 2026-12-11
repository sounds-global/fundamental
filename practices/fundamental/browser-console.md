# The test browser's console: what a line holds

`fundamental_test_browser`'s `Page::console()` answers every console line and uncaught exception
the page wrote so far, as `ConsoleLine { level, text }`. Browser tests use it to assert an
event the page logs (a navigator fallback, a refused state), beside `assert_no_console_error`.

## Use

- Match on `level` (`"info"`, `"debug"`, `"warning"`, `"error"`, `"exception"`) and on a part of
  `text`.
- `text` is the call's arguments joined by spaces, each string argument as it is. Put every
  value a test must see in the message string itself, not only in the context object.

```js
// In the page: the fragment is in the message, the context object follows.
console.info(`fundamental: the address's fragment ${hash} names no element; …`, { url: location.href });
```

```rust
let console = page.console();
assert!(
    console.iter().any(|line| line.level == "info"
        && line.text.contains("fragment #nowhere names no element")),
    "{console:?}"
);
```

## Avoid

- Asserting a value that is only in the context object: an object argument is recorded as its
  DevTools `description` (`Object`), never its fields, so the assertion can never hold.
- Asserting the whole `text`: the context object's description is appended to it.

## Source

`crates/test_browser/src/page.rs`, the `Runtime.consoleAPICalled` arm of `listen`, which keeps
`arg.value` for strings and `arg.description` for every other argument. Checked 2026-12-11.
