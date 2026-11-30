//! What the integration tests of the `fun` binary share.

#[allow(dead_code, reason = "each test binary uses its own subset")]
#[expect(
    clippy::allow_attributes,
    reason = "an `expect` would fail in the binaries that use all of it"
)]
mod cargo_in_generated;
#[allow(dead_code, reason = "each test binary uses its own subset")]
#[expect(
    clippy::allow_attributes,
    reason = "an `expect` would fail in the binaries that use all of it"
)]
mod fun_in;
#[allow(dead_code, reason = "each test binary uses its own subset")]
#[expect(
    clippy::allow_attributes,
    reason = "an `expect` would fail in the binaries that use all of it"
)]
mod generated_build_dir;
mod manifest_text;
mod rewrite;
mod single_domain_project;

#[allow(unused_imports)]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "each test binary uses its own subset"
)]
pub use cargo_in_generated::cargo_in_generated;
#[allow(unused_imports)]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "each test binary uses its own subset"
)]
pub use fun_in::fun_in;
#[allow(unused_imports)]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "each test binary uses its own subset"
)]
pub use generated_build_dir::generated_build_dir;
#[allow(unused_imports)]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "each test binary uses its own subset"
)]
pub use manifest_text::manifest_text;
#[allow(unused_imports)]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "each test binary uses its own subset"
)]
pub use rewrite::rewrite;
#[allow(unused_imports)]
#[expect(
    clippy::allow_attributes,
    clippy::allow_attributes_without_reason,
    reason = "each test binary uses its own subset"
)]
pub use single_domain_project::{SINGLE, single_domain_project};
