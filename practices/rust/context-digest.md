# Context digests: one typed digest per purpose

`fundamental_canonical::ContextDigest<C>` is how this code base derives a digest of its own data
(an asset's version, a stored key, a name for a set of values). It is BLAKE3 in `derive_key` mode
under the context string of a marker type `C`, over length-prefixed parts.

## Use

- Declare one marker per purpose, `pub(crate)` in the crate that derives it, with a context
  string that names the crate, a version and the purpose. Two purposes never share a marker, so
  their digests never collide.
- Pass the parts separately: `derive(&[a, b, c])` length-prefixes each one, so `["ab", "c"]` and
  `["a", "bc"]` give different digests. Feed values in a fixed order (a `BTreeMap`'s order).
- The full form travels as `to_base64url()` (43 characters). A shorter form takes
  `prefix::<N>()` (`N` at most 32) and encodes those bytes itself, for example as hex.

```rust
use fundamental_canonical::{ContextDigest, DigestContext};

struct ThingName;
impl DigestContext for ThingName {
    const CONTEXT: &'static str = "fundamental.server.v1 thing name";
}

let digest = ContextDigest::<ThingName>::derive(&[b"path", b"version"]);
let short: String = digest.prefix::<8>().iter().map(|b| format!("{b:02x}")).collect();
assert_eq!(short.len(), 16);
```

## Avoid

- Hashing with `blake3`, `sha2` or `std::hash` directly: the context string and the length
  prefixes are what keep two purposes and two splits of the same bytes apart.
- Joining parts into one string with a separator before digesting: a part that contains the
  separator aliases another split.
- Printing a digest with `{:?}`: `Debug` is redacted on purpose, since a derived key can be a
  correlation handle.
- Adding a hashing dependency to `fundamental_core`: it has none and builds without `std`;
  derive a digest in a crate that depends on `fundamental_canonical` (the server does).

## Source

`crates/canonical/src/context_digest.rs` and `crates/server/src/static_asset.rs` (the asset
version) in this repository, checked 2026-12-10.
