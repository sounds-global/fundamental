# Context digests: one typed digest per purpose

`fundamental_canonical::ContextDigest<C>` is how this code base derives a digest of its own data
(an asset's version, an event payload's digest, a key derived from a value). It is BLAKE3 in
`derive_key` mode under the context string of a marker type `C`, over length-prefixed parts.

## Use

- Declare one marker per purpose, `pub(crate)` or private in the crate that derives it. Two
  purposes never share a marker, so their digests never collide.
- Write a new marker's context string in BLAKE3's own format, `"[application] [commit
  timestamp] [purpose]"`: `fundamental <crate> <date> <purpose>`, the date the marker was written.
  The code base also holds an older form, `fundamental.<crate>.v1 <purpose>` (server, jobs).
  Never change an existing string: that changes every digest derived under it.
- Pass the parts separately: `derive(&[a, b, c])` length-prefixes each one, so `["ab", "c"]` and
  `["a", "bc"]` give different digests. Feed values in a fixed order (a `BTreeMap`'s order).
- The full form travels as `to_base64url()` (43 characters). A narrower form takes the first
  `N` bytes with `prefix::<N>()` (`N` at most 32), for a key column or a short name.

```rust
use fundamental_canonical::{ContextDigest, DigestContext};

struct ThingName;
impl DigestContext for ThingName {
    const CONTEXT: &'static str = "fundamental example 2026-12-10 thing name";
}

let digest = ContextDigest::<ThingName>::derive(&[b"first part", b"second part"]);
let full: String = digest.to_base64url();
let narrow: [u8; 16] = digest.prefix::<16>();
```

## Avoid

- Hashing with `blake3`, `sha2` or `std::hash` directly: the context string and the length
  prefixes are what keep two purposes and two splits of the same bytes apart.
- A context string computed at run time: BLAKE3 asks for one that is hardcoded, globally unique
  and application-specific.
- Joining parts into one string with a separator before digesting: a part that contains the
  separator aliases another split.
- Printing a digest with `{:?}`: `Debug` is redacted on purpose, since a derived key can be a
  correlation handle.
- Adding a hashing dependency to `fundamental_core`: it has none and builds without `std`;
  derive a digest in a crate that depends on `fundamental_canonical` (the server does).

## Source

`crates/canonical/src/context_digest.rs` (`fundamental_canonical` 0.1.0, over `blake3` 1.8.5),
`crates/server/src/static_asset_content.rs` and `crates/nats/src/message/event_payload.rs` in
this repository; the context-string format from the `blake3` 1.8.5 documentation of
`derive_key` (<https://docs.rs/blake3/1.8.5/blake3/fn.derive_key.html>). Checked 2026-12-10.
