//! `mount_jobs! { LapseHold, SendReminder }`: an app's jobs registered from one list.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;

use super::mount_expansion::expand_mounts;
use super::named_declaration::NamedDeclaration;
use super::named_mounts::NamedMounts;
use super::recorded_names::RecordedNames;
use crate::derives::jobs_path;

pub(crate) fn expand(input: TokenStream) -> TokenStream {
    expand_mounts(input, NamedDeclaration::Job, build)
}

fn build(parsed: &NamedMounts, recorded: &RecordedNames) -> TokenStream2 {
    let markers = &parsed.markers;
    let jobs = jobs_path();
    let names: Vec<TokenStream2> = markers
        .iter()
        .map(|marker| quote! { <#marker as #jobs::JobFunction>::NAME })
        .collect();
    let check = recorded.check(NamedDeclaration::Job, &names, &parsed.retired);

    quote! {
        #check

        /// Mounts every job listed in `mount_jobs!` on `mounts`, returning it for a
        /// `JobsSurface`.
        pub fn register_jobs<S>(mounts: #jobs::JobMounts<S>) -> #jobs::JobMounts<S>
        where
            S: ::core::marker::Send + ::core::marker::Sync + 'static,
            #( #markers: #jobs::JobFunction<State = S>, )*
        {
            mounts
                #( .mount::<#markers>() )*
        }
    }
}

#[cfg(test)]
mod tests {
    use syn::parse_quote;

    use super::*;

    /// What a list of one job and one retired name expands to.
    fn with_a_retired_name() -> String {
        let parsed: NamedMounts = parse_quote!(LapseHold, retired = ["send_reminder"]);
        build(&parsed, &RecordedNames::default()).to_string()
    }

    #[test]
    fn every_listed_marker_is_mounted_in_order() {
        let parsed: NamedMounts = parse_quote!(domain::jobs::LapseHold, SendReminder,);
        let expanded = build(&parsed, &RecordedNames::default()).to_string();
        let first = expanded
            .find(". mount :: < domain :: jobs :: LapseHold > ()")
            .expect("the first job is mounted");
        let second = expanded
            .find(". mount :: < SendReminder > ()")
            .expect("the second job is mounted");
        assert!(first < second, "{expanded}");
    }

    #[test]
    fn an_empty_list_registers_nothing() {
        let parsed: NamedMounts = parse_quote!();
        let expanded = build(&parsed, &RecordedNames::default()).to_string();
        assert!(
            expanded.contains("pub fn register_jobs") && !expanded.contains(". mount"),
            "{expanded}"
        );
    }

    #[test]
    fn the_list_is_checked_against_the_names_of_its_jobs() {
        let expanded = with_a_retired_name();
        assert!(expanded.contains(":: JobFunction > :: NAME]"), "{expanded}");
    }

    #[test]
    fn a_retired_name_is_checked_as_retired_in_mount_jobs() {
        let expanded = with_a_retired_name();
        assert!(
            expanded.contains("if mounted (\"send_reminder\")")
                && expanded.contains("`mount_jobs!`"),
            "{expanded}"
        );
    }

    #[test]
    fn a_retired_name_is_not_mounted() {
        let expanded = with_a_retired_name();
        assert_eq!(expanded.matches(". mount :: <").count(), 1, "{expanded}");
    }
}
