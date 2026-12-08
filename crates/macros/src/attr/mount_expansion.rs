//! What `mount_jobs!`, `mount_slices!` and `mount_projections!` share in expanding: the list
//! parsed, and the names the crate recorded for it.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use syn::parse_macro_input;

use super::named_declaration::NamedDeclaration;
use super::named_mounts::NamedMounts;
use super::recorded_names::RecordedNames;

/// Expands the mount list `input` of `declaration` with `build`, which is given the list and
/// the names of `declaration` the crate being compiled recorded. A list that does not parse,
/// or a `names.lock` that cannot be used, is a compile error instead.
pub(crate) fn expand_mounts(
    input: TokenStream,
    declaration: NamedDeclaration,
    build: fn(&NamedMounts, &RecordedNames) -> TokenStream2,
) -> TokenStream {
    let parsed = parse_macro_input!(input as NamedMounts);
    match RecordedNames::of_this_crate(declaration) {
        Ok(recorded) => build(&parsed, &recorded).into(),
        Err(error) => error.to_compile_error().into(),
    }
}
