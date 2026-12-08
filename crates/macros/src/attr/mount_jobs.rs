//! `mount_jobs! { LapseHold, SendReminder }`: an app's jobs registered from one list.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::parse_macro_input;

use super::named_declaration::NamedDeclaration;
use super::named_mounts::NamedMounts;
use super::recorded_names::RecordedNames;
use crate::derives::jobs_path;

pub(crate) fn expand(input: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(input as NamedMounts);
    match RecordedNames::of_this_crate(NamedDeclaration::Job) {
        Ok(recorded) => build(&parsed, &recorded).into(),
        Err(error) => error.to_compile_error().into(),
    }
}

fn build(parsed: &NamedMounts, recorded: &RecordedNames) -> TokenStream2 {
    let markers = &parsed.markers;
    let jobs = jobs_path();
    let names: Vec<TokenStream2> = markers
        .iter()
        .map(|marker| quote! { <#marker as #jobs::JobFunction>::NAME })
        .collect();
    let check = recorded.check(NamedDeclaration::Job, "mount_jobs", &names, &parsed.retired);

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

    #[test]
    fn every_listed_marker_is_mounted_in_order() {
        let parsed: NamedMounts = parse_quote!(domain::jobs::LapseHold, SendReminder,);
        assert_eq!(parsed.markers.len(), 2);
        let expanded = build(&parsed, &RecordedNames::default()).to_string();
        assert!(expanded.contains("pub fn register_jobs"), "{expanded}");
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
        assert!(expanded.contains("pub fn register_jobs"), "{expanded}");
        assert!(!expanded.contains(". mount"), "{expanded}");
    }

    #[test]
    fn the_list_is_checked_against_the_names_of_its_jobs_and_a_retired_name_is_not_mounted() {
        let parsed: NamedMounts = parse_quote!(LapseHold, retired = ["send_reminder"]);
        let expanded = build(&parsed, &RecordedNames::default()).to_string();
        assert!(expanded.contains(":: JobFunction > :: NAME]"), "{expanded}");
        assert!(
            expanded.contains("if mounted (\"send_reminder\")"),
            "{expanded}"
        );
        assert!(expanded.contains("`mount_jobs!`"), "{expanded}");
        assert_eq!(expanded.matches(". mount :: <").count(), 1, "{expanded}");
    }
}
