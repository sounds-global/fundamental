//! What `mount_jobs!`, `mount_slices!` and `mount_projections!` share in expanding: the list
//! parsed, and the names the crate recorded for it.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use syn::parse_macro_input;

use super::recorded_names::RecordedNames;
use fundamental_stored_names::{MountList, StoredNameKind};

/// Expands the mount list `input` of `kind` with `build`, which is given the list and the names
/// of `kind` the crate being compiled recorded. A list that does not parse,
/// or a `names.lock` that cannot be used, is a compile error instead.
pub(crate) fn expand_mounts(
    input: TokenStream,
    kind: StoredNameKind,
    build: fn(&MountList, &RecordedNames) -> TokenStream2,
) -> TokenStream {
    let parsed = parse_macro_input!(input as MountList);
    match RecordedNames::of_this_crate(kind) {
        Ok(recorded) => build(&parsed, &recorded).into(),
        Err(error) => error.to_compile_error().into(),
    }
}
