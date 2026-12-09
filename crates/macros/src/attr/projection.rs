//! `#[projection]`: a recompute handler bound to a projection model and its sources, mounted by `mount_projections!`.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Ident, ItemFn, Token, Type, Visibility, parenthesized, parse_macro_input};

use super::marker_name::marker_name;
use super::stored_name::StoredName;
use crate::derives::{sync_path, sync_server_path};
use fundamental_stored_names::StoredNameKind;

pub(crate) fn expand(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as ProjectionArgs);
    let item = parse_macro_input!(item as ItemFn);

    match build(args, item) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// The parsed arguments: the projection model, its source models and its stable name, which
/// defaults to the handler's.
struct ProjectionArgs {
    model: Type,
    sources: Vec<Type>,
    name: StoredName,
}

impl Parse for ProjectionArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let model: Type = input.parse().map_err(|_| {
            input.error(
                "`#[projection]` expects a projection model, as in \
                 `#[projection(ChannelSummary, sources(Message))]`",
            )
        })?;
        input.parse::<Token![,]>()?;

        let keyword: Ident = input.parse()?;
        if keyword != "sources" {
            return Err(syn::Error::new_spanned(
                keyword,
                "`#[projection]` expects `sources(..)` after the model, listing the \
                 source models whose changes trigger a recompute",
            ));
        }
        let content;
        parenthesized!(content in input);
        let sources: Punctuated<Type, Token![,]> = Punctuated::parse_terminated(&content)?;
        let name = StoredName::parse_trailing(input)?;

        Ok(Self {
            model,
            sources: sources.into_iter().collect(),
            name,
        })
    }
}

fn build(args: ProjectionArgs, item: ItemFn) -> syn::Result<TokenStream2> {
    if item.sig.asyncness.is_none() {
        return Err(syn::Error::new_spanned(
            item.sig.fn_token,
            "a `#[projection]` recompute handler must be an `async fn`",
        ));
    }
    if args.sources.is_empty() {
        return Err(syn::Error::new_spanned(
            &item.sig.ident,
            "`#[projection]` needs at least one source model, as in `sources(Message)`",
        ));
    }

    let sync = sync_path();
    let sync_server = sync_server_path();

    let handler = &item.sig.ident;
    let vis = &item.vis;
    let marker = marker_name(handler);
    let model = &args.model;
    let sources = &args.sources;
    let name = args.name.resolve(handler, StoredNameKind::Projection)?;

    let mut handler_item = item.clone();
    handler_item.vis = Visibility::Inherited;

    let doc = format!(
        "Typed handle for the `{}` projection — list it in `mount_projections!` to maintain it.",
        name.value()
    );

    Ok(quote! {
        #[doc = #doc]
        #[allow(dead_code)]
        #vis struct #marker;

        impl #marker {
            /// The name the projection is stored under.
            pub const NAME: &'static str = #name;
        }

        // Named bare inside the `wasm32`-gated impl, since these are server-only.
        #[cfg(not(target_arch = "wasm32"))]
        impl #sync_server::ServerProjection for #marker {
            fn register(
                registry: #sync_server::ProjectionRegistry,
            ) -> #sync_server::ProjectionRegistry {
                #[allow(unused_imports)]
                use #sync_server::{ProjectionContext, ProjectionError, ProjectionUpdate};
                #[allow(unused_imports)]
                use #sync::SyncChange;
                #handler_item
                registry
                    #( .define::<#model, #sources, _, _>(#name, #handler) )*
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use fundamental_stored_names::GIVEN_NAME_CASES;

    use super::*;
    use proc_macro2::Span;
    use syn::{LitStr, parse_quote};

    fn args(model: Type, sources: Vec<Type>, name: &str) -> ProjectionArgs {
        ProjectionArgs {
            model,
            sources,
            name: StoredName(Some(LitStr::new(name, Span::call_site()))),
        }
    }

    #[test]
    fn each_attribute_of_the_shared_cases_gives_the_name_the_cli_reads_from_it() {
        let cases = GIVEN_NAME_CASES
            .iter()
            .filter(|case| case.kind == StoredNameKind::Projection);
        for case in cases {
            let args: ProjectionArgs = case
                .parsed()
                .expect(case.attribute)
                .parse_args()
                .expect(case.attribute);
            let given = args.name.0.map(|name| name.value());
            assert_eq!(given.as_deref(), case.given, "{}", case.attribute);
        }
    }

    #[test]
    fn parses_without_a_name() {
        let inferred: ProjectionArgs = parse_quote!(Summary, sources(Message));
        assert!(inferred.name.0.is_none());
    }

    #[test]
    fn parses_the_sources() {
        let parsed: ProjectionArgs = parse_quote!(Summary, sources(Message, Membership));
        assert_eq!(parsed.sources.len(), 2);
    }

    #[test]
    fn parses_a_keyed_name() {
        let keyed: ProjectionArgs = parse_quote!(Summary, sources(Message), name = "s");
        assert_eq!(keyed.name.0.expect("a name").value(), "s");
    }

    #[test]
    fn parses_a_positional_name() {
        let positional: ProjectionArgs = parse_quote!(Summary, sources(Message), "s",);
        assert_eq!(positional.name.0.expect("a name").value(), "s");
    }

    #[test]
    fn a_name_that_is_not_a_stored_name_is_an_error() {
        let item: ItemFn = parse_quote! {
            async fn summarize(
                ctx: ProjectionContext,
                change: SyncChange,
            ) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
                Ok(Vec::new())
            }
        };
        let err = build(
            args(parse_quote!(Summary), vec![parse_quote!(Message)], "S"),
            item,
        )
        .expect_err("not stored");
        assert!(
            err.to_string().contains("not a valid projection name"),
            "{err}"
        );
    }

    #[test]
    fn emits_a_marker_and_a_define_per_source() {
        let item: ItemFn = parse_quote! {
            async fn summarize_channel(
                ctx: ProjectionContext,
                change: SyncChange,
            ) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
                Ok(Vec::new())
            }
        };
        let expanded = build(
            args(
                parse_quote!(ChannelSummary),
                vec![parse_quote!(Message), parse_quote!(Membership)],
                "channel_summary",
            ),
            item,
        )
        .expect("expands")
        .to_string();

        assert!(expanded.contains("struct SummarizeChannel"));
        assert!(expanded.contains("ServerProjection for SummarizeChannel"));
        assert!(expanded.contains("fn register"));
        assert!(expanded.contains(":: < ChannelSummary , Message , _ , _ >"));
        assert!(expanded.contains(":: < ChannelSummary , Membership , _ , _ >"));
        assert!(expanded.contains("\"channel_summary\""));
        assert!(expanded.contains("fn summarize_channel"));
        assert!(expanded.contains("(\"channel_summary\" , summarize_channel)"));
    }

    #[test]
    fn the_impl_is_gated_off_the_browser_target() {
        let item: ItemFn = parse_quote! {
            async fn summarize(
                ctx: ProjectionContext,
                change: SyncChange,
            ) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
                Ok(Vec::new())
            }
        };
        let expanded = build(
            args(parse_quote!(Summary), vec![parse_quote!(Message)], "s"),
            item,
        )
        .expect("expands")
        .to_string();
        assert!(expanded.contains("cfg (not (target_arch = \"wasm32\"))"));
    }

    #[test]
    fn a_non_async_handler_is_an_error() {
        let item: ItemFn = parse_quote! {
            fn summarize(
                ctx: ProjectionContext,
                change: SyncChange,
            ) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
                Ok(Vec::new())
            }
        };
        let err = build(
            args(parse_quote!(Summary), vec![parse_quote!(Message)], "s"),
            item,
        )
        .expect_err("must be async");
        assert!(err.to_string().contains("must be an `async fn`"));
    }

    #[test]
    fn no_sources_is_an_error() {
        let item: ItemFn = parse_quote! {
            async fn summarize(
                ctx: ProjectionContext,
                change: SyncChange,
            ) -> Result<Vec<ProjectionUpdate>, ProjectionError> {
                Ok(Vec::new())
            }
        };
        let err =
            build(args(parse_quote!(Summary), Vec::new(), "s"), item).expect_err("needs a source");
        assert!(err.to_string().contains("at least one source"));
    }
}
