//! `mount_jobs! { LapseHold, SendReminder }`: an app's jobs registered from one list.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Path, Token, parse_macro_input};

use crate::derives::jobs_path;

struct MountJobs {
    jobs: Punctuated<Path, Token![,]>,
}

impl Parse for MountJobs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Ok(Self {
            jobs: Punctuated::parse_terminated(input)?,
        })
    }
}

pub(crate) fn expand(input: TokenStream) -> TokenStream {
    let parsed = parse_macro_input!(input as MountJobs);
    build(&parsed).into()
}

fn build(parsed: &MountJobs) -> TokenStream2 {
    let markers: Vec<&Path> = parsed.jobs.iter().collect();
    let jobs = jobs_path();

    quote! {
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
        let parsed: MountJobs = parse_quote!(domain::jobs::LapseHold, SendReminder,);
        assert_eq!(parsed.jobs.len(), 2);
        let expanded = build(&parsed).to_string();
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
        let parsed: MountJobs = parse_quote!();
        let expanded = build(&parsed).to_string();
        assert!(expanded.contains("pub fn register_jobs"), "{expanded}");
        assert!(!expanded.contains(". mount"), "{expanded}");
    }
}
