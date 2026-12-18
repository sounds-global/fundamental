//! `#[job]`: a durable job declared as a function, mounted by `mount_jobs!`.

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{
    FnArg, GenericArgument, Ident, ItemFn, LitStr, PathArguments, PathSegment, ReturnType,
    Signature, Token, Type, parse_macro_input,
};

use super::marker_name::marker_name;
use super::stored_name::StoredName;
use crate::derives::jobs_path;
use fundamental_stored_names::StoredNameKind;

/// What a job function looks like, quoted by every signature error.
const EXPECTED: &str = "a `#[job]` function is `async fn name(ctx: JobContext<'_, State>, \
                        job: &FiringJob<Name>) -> Result<Fire, AnyError>`, where `Name` is the \
                        function's name in PascalCase";

/// Entry point for `#[job]`, `#[job(name = "…")]`, `#[job(isolation = …)]` and
/// `#[job(every = "…")]`.
pub(crate) fn expand(attr: TokenStream, item: TokenStream) -> TokenStream {
    let args = parse_macro_input!(attr as JobArgs);
    let item = parse_macro_input!(item as ItemFn);

    build(&args, &item).into()
}

/// The longest `every`: 366 days, as the jobs crate's interval bound.
const MAX_EVERY_SECS: u64 = 366 * 24 * 60 * 60;

/// The seconds of an `every` spelling: a whole number and one unit, `s`, `m`, `h` or `d`, from one
/// second to 366 days.
fn every_secs(every: &LitStr) -> syn::Result<u64> {
    let spelling = every.value();
    let seconds = spelling
        .split_at_checked(spelling.len().saturating_sub(1))
        .and_then(|(digits, unit)| {
            let unit = match unit {
                "s" => 1,
                "m" => 60,
                "h" => 3_600,
                "d" => 86_400,
                _ => return None,
            };
            if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            digits.parse::<u64>().ok()?.checked_mul(unit)
        });
    match seconds {
        Some(seconds) if (1..=MAX_EVERY_SECS).contains(&seconds) => Ok(seconds),
        _ => Err(syn::Error::new(
            every.span(),
            format!(
                "`{spelling}` is not an interval: write a whole number and one unit, `s`, `m`, \
                 `h` or `d`, from one second to 366 days, as in \"30s\", \"1m\", \"15m\", \
                 \"1h\" or \"1d\""
            ),
        )),
    }
}

/// The parsed `#[job(...)]` arguments; `name` defaults to the function's.
#[derive(Default)]
struct JobArgs {
    name: Option<LitStr>,
    isolation: Option<Ident>,
    every: Option<LitStr>,
}

impl Parse for JobArgs {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut args = Self::default();
        while !input.is_empty() {
            let key: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            if key == "name" {
                set_once(&mut args.name, &key, input)?;
            } else if key == "isolation" {
                set_once(&mut args.isolation, &key, input)?;
            } else if key == "every" {
                set_once(&mut args.every, &key, input)?;
            } else {
                return Err(syn::Error::new_spanned(
                    key,
                    "`#[job]` takes `name = \"…\"`, `isolation = …` and `every = \"…\"`, as in \
                     `#[job(name = \"hold.lapse\", isolation = Serializable, every = \"1m\")]`",
                ));
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(args)
    }
}

/// Parses the value of `key` into `slot`, refusing a key given twice.
fn set_once<T: Parse>(slot: &mut Option<T>, key: &Ident, input: ParseStream) -> syn::Result<()> {
    if slot.is_some() {
        return Err(syn::Error::new_spanned(
            key,
            format!("`{key}` is given twice"),
        ));
    }
    *slot = Some(input.parse()?);
    Ok(())
}

/// The function as written, its marker, and the marker's `JobFunction` impl.
///
/// A refused declaration keeps the function and the marker, so the one error reported is the
/// refusal and not what would follow from their absence.
fn build(args: &JobArgs, item: &ItemFn) -> TokenStream2 {
    let handler = &item.sig.ident;
    let declared = declaration(args, item);
    let (name, every) = match &declared {
        Ok((_, name, every)) => (name.clone(), *every),
        Err(_) => (LitStr::new(&handler.to_string(), handler.span()), None),
    };
    let marker = marker_arm(item, &name, every);
    let function = match declared {
        Ok((state, name, _)) => function_arm(args, item, state, &name),
        Err(refusal) => refusal.to_compile_error(),
    };
    quote! {
        #item
        #marker
        #function
    }
}

/// The state type, stored name and interval in seconds a well-formed job function declares.
fn declaration<'a>(
    args: &JobArgs,
    item: &'a ItemFn,
) -> syn::Result<(&'a Type, LitStr, Option<u64>)> {
    let state = state_type(item)?;
    let name = StoredName(args.name.clone()).resolve(&item.sig.ident, StoredNameKind::Job)?;
    let every = args.every.as_ref().map(every_secs).transpose()?;
    Ok((state, name, every))
}

/// The marker type, a job kind of the one kind `name`, repeating every `every` seconds if given.
fn marker_arm(item: &ItemFn, name: &LitStr, every: Option<u64>) -> TokenStream2 {
    let jobs = jobs_path();
    let vis = &item.vis;
    let marker = marker_ident(item);
    let doc = format!(
        "The `{}` job — schedule it by this marker, and list it in `mount_jobs!` to fire it.",
        name.value()
    );

    let repeats = every.map(|secs| {
        quote! {
            fn every(&self) -> ::core::option::Option<::core::time::Duration> {
                ::core::option::Option::Some(::core::time::Duration::from_secs(#secs))
            }
        }
    });

    quote! {
        #[doc = #doc]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[allow(dead_code)]
        #vis struct #marker;

        impl #jobs::__macro_support::Variant for #marker {
            const KEY: &'static str = "job";
            const OPTIONS: &'static [Self] = &[Self];

            fn value(&self) -> &'static str {
                #name
            }

            fn from_value(value: &str) -> ::core::option::Option<Self> {
                (value == #name).then_some(Self)
            }
        }

        impl #jobs::JobKind for #marker {
            #repeats
        }
    }
}

fn marker_ident(item: &ItemFn) -> Ident {
    marker_name(&item.sig.ident)
}

/// The marker's `JobFunction` impl, which calls the function.
fn function_arm(args: &JobArgs, item: &ItemFn, state: &Type, name: &LitStr) -> TokenStream2 {
    let jobs = jobs_path();
    let handler = &item.sig.ident;
    let marker = marker_ident(item);
    let isolation = args.isolation.as_ref().map(|level| {
        quote! {
            const ISOLATION: #jobs::__macro_support::IsolationLevel =
                #jobs::__macro_support::IsolationLevel::#level;
        }
    });

    quote! {
        impl #jobs::JobFunction for #marker {
            type State = #state;
            const NAME: &'static str = #name;
            #isolation

            fn fire<'a>(
                ctx: #jobs::JobContext<'a, Self::State>,
                job: &'a #jobs::FiringJob<Self>,
            ) -> impl ::core::future::Future<
                Output = ::core::result::Result<#jobs::Fire, #jobs::__macro_support::AnyError>,
            > + ::core::marker::Send + 'a {
                #handler(ctx, job)
            }
        }
    }
}

/// The state type named by the function's `JobContext<'_, State>` parameter, once the signature
/// has the shape of a job function.
fn state_type(item: &ItemFn) -> syn::Result<&Type> {
    let sig = &item.sig;
    if sig.asyncness.is_none() {
        return Err(expected(
            sig.fn_token.span(),
            "this function is not `async`",
        ));
    }
    if !sig.generics.params.is_empty() {
        return Err(expected(
            sig.generics.span(),
            "this function is generic, and a job names its one state type",
        ));
    }
    if sig.inputs.len() != 2 {
        return Err(expected(
            sig.paren_token.span.join(),
            &format!("this function takes {} parameter(s)", sig.inputs.len()),
        ));
    }
    let state = context_state(sig)?;
    check_firing_job(item)?;
    check_answer(sig)?;
    Ok(state)
}

/// The `State` of the first parameter, which is `JobContext<'_, State>`.
fn context_state(sig: &Signature) -> syn::Result<&Type> {
    let context = match sig.inputs.first() {
        Some(FnArg::Typed(context)) => context.ty.as_ref(),
        Some(FnArg::Receiver(receiver)) => {
            return Err(expected(receiver.span(), "this function takes `self`"));
        }
        None => return Err(expected(sig.ident.span(), "this function takes no context")),
    };
    let state = last_segment(context)
        .filter(|segment| segment.ident == "JobContext")
        .map(type_arguments);
    match state.as_deref() {
        Some([state]) => Ok(state),
        _ => Err(expected(
            context.span(),
            "its first parameter is not the context, as in `JobContext<'_, AppState>`",
        )),
    }
}

/// Checks that the second parameter is `&FiringJob<Marker>`, of the function's own marker.
fn check_firing_job(item: &ItemFn) -> syn::Result<()> {
    let marker = marker_ident(item);
    let Some(job) = item.sig.inputs.iter().nth(1) else {
        return Err(expected(
            item.sig.ident.span(),
            "this function takes no firing job",
        ));
    };
    let fires_marker = match job {
        FnArg::Typed(job) => match job.ty.as_ref() {
            Type::Reference(reference) if reference.mutability.is_none() => {
                last_segment(&reference.elem)
                    .filter(|segment| segment.ident == "FiringJob")
                    .map(type_arguments)
                    .is_some_and(|kinds| matches!(kinds[..], [kind] if is_named(kind, &marker)))
            }
            _ => false,
        },
        FnArg::Receiver(_) => false,
    };
    if fires_marker {
        Ok(())
    } else {
        Err(expected(
            job.span(),
            &format!("its second parameter is not `&FiringJob<{marker}>`"),
        ))
    }
}

/// Checks that the function returns `Result<Fire, AnyError>`.
fn check_answer(sig: &Signature) -> syn::Result<()> {
    let ReturnType::Type(_, answer) = &sig.output else {
        return Err(expected(sig.ident.span(), "this function returns nothing"));
    };
    let answers_a_fire = last_segment(answer)
        .filter(|segment| segment.ident == "Result")
        .map(type_arguments)
        .is_some_and(|answered| {
            matches!(
                answered[..],
                [fire, error] if is_named(fire, "Fire") && is_named(error, "AnyError")
            )
        });
    if answers_a_fire {
        Ok(())
    } else {
        Err(expected(
            answer.span(),
            "it does not return `Result<Fire, AnyError>`",
        ))
    }
}

/// The last segment of `ty` when it is a plain path, as `JobContext<'_, App>` of
/// `fundamental::jobs::JobContext<'_, App>`.
fn last_segment(ty: &Type) -> Option<&PathSegment> {
    match ty {
        Type::Path(path) if path.qself.is_none() => path.path.segments.last(),
        _ => None,
    }
}

/// The type arguments of `segment`, without its lifetimes.
fn type_arguments(segment: &PathSegment) -> Vec<&Type> {
    let PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return Vec::new();
    };
    arguments
        .args
        .iter()
        .filter_map(|argument| match argument {
            GenericArgument::Type(argument) => Some(argument),
            _ => None,
        })
        .collect()
}

/// Whether `ty` is a path ending in `name`, with no argument of its own.
fn is_named<N: ?Sized>(ty: &Type, name: &N) -> bool
where
    Ident: PartialEq<N>,
{
    last_segment(ty).is_some_and(|segment| segment.ident == *name && segment.arguments.is_none())
}

fn expected(span: Span, found: &str) -> syn::Error {
    syn::Error::new(span, format!("{EXPECTED}; {found}"))
}

#[cfg(test)]
mod tests {
    use syn::parse_quote;

    use fundamental_stored_names::GIVEN_NAME_CASES;

    use super::*;

    fn lapse_hold() -> ItemFn {
        parse_quote! {
            pub async fn lapse_hold(
                ctx: JobContext<'_, AppState>,
                job: &FiringJob<LapseHold>,
            ) -> Result<Fire, AnyError> {
                Ok(Fire::Done)
            }
        }
    }

    fn refusal(args: &JobArgs, item: &ItemFn) -> String {
        let refused = declaration(args, item).expect_err("refused").to_string();
        let expanded = build(args, item).to_string();
        assert!(expanded.contains("compile_error"), "{expanded}");
        assert!(!expanded.contains("JobFunction for"), "{expanded}");
        refused
    }

    #[test]
    fn the_marker_is_the_function_name_in_pascal_case_and_takes_its_visibility() {
        let expanded = build(&JobArgs::default(), &lapse_hold()).to_string();
        assert!(!expanded.contains("compile_error"), "{expanded}");
        assert!(expanded.contains("pub struct LapseHold"), "{expanded}");
        assert!(expanded.contains("JobFunction for LapseHold"), "{expanded}");
        assert!(expanded.contains("type State = AppState"), "{expanded}");
        assert!(expanded.contains("pub async fn lapse_hold"), "{expanded}");
    }

    #[test]
    fn the_name_is_the_functions_unless_one_is_given() {
        let inferred = build(&JobArgs::default(), &lapse_hold()).to_string();
        assert!(inferred.contains("\"lapse_hold\""), "{inferred}");
        let given: JobArgs = parse_quote!(name = "hold.lapse");
        let named = build(&given, &lapse_hold()).to_string();
        assert!(named.contains("\"hold.lapse\""), "{named}");
        assert!(!named.contains("\"lapse_hold\""), "{named}");
    }

    #[test]
    fn the_isolation_is_emitted_only_when_given() {
        let defaulted = build(&JobArgs::default(), &lapse_hold()).to_string();
        assert!(!defaulted.contains("const ISOLATION"), "{defaulted}");
        let given: JobArgs = parse_quote!(isolation = Serializable);
        let serializable = build(&given, &lapse_hold()).to_string();
        assert!(
            serializable.contains("IsolationLevel :: Serializable"),
            "{serializable}"
        );
    }

    #[test]
    fn a_name_that_cannot_be_stored_is_refused() {
        for name in ["Hold Lapse", "9lives", "hold/lapse", ""] {
            let args = JobArgs {
                name: Some(LitStr::new(name, Span::call_site())),
                ..JobArgs::default()
            };
            let refused = refusal(&args, &lapse_hold());
            assert!(
                refused.contains(&format!("`{name}` is not a valid job name")),
                "{refused}"
            );
            assert!(!refused.contains("give the job one"), "{refused}");
        }
    }

    #[test]
    fn a_raw_function_name_is_stored_without_its_prefix() {
        let item: ItemFn = parse_quote! {
            async fn r#type(ctx: JobContext<'_, App>, job: &FiringJob<Lapse>) -> Result<Fire, AnyError> {
                Ok(Fire::Done)
            }
        };
        let name = StoredName(None)
            .resolve(&item.sig.ident, StoredNameKind::Job)
            .expect("a stored name");
        assert_eq!(name.value(), "type");
    }

    #[test]
    fn an_inferred_name_that_cannot_be_stored_names_the_fix() {
        let item: ItemFn = parse_quote! {
            async fn _lapse(ctx: JobContext<'_, App>, job: &FiringJob<Lapse>) -> Result<Fire, AnyError> {
                Ok(Fire::Done)
            }
        };
        let refused = refusal(&JobArgs::default(), &item);
        assert!(
            refused.contains("the function's name `_lapse` is not a valid job name"),
            "{refused}"
        );
        assert!(
            refused.contains("give the job one with `name = \"…\"`"),
            "{refused}"
        );
    }

    /// Asserts that each of `cases` is refused with what a job function looks like and `found`.
    fn assert_each_refused<const N: usize>(cases: [(ItemFn, &str); N]) {
        for (item, found) in cases {
            let refused = refusal(&JobArgs::default(), &item);
            assert!(refused.contains(EXPECTED), "{refused}");
            assert!(refused.contains(found), "{refused}");
        }
    }

    #[test]
    fn each_wrong_shape_says_what_is_expected_and_what_was_found() {
        assert_each_refused([
            (
                parse_quote! {
                    fn lapse(ctx: JobContext<'_, App>, job: &FiringJob<Lapse>) -> Result<Fire, AnyError> {
                        Ok(Fire::Done)
                    }
                },
                "is not `async`",
            ),
            (
                parse_quote! {
                    async fn lapse(ctx: JobContext<'_, App>) -> Result<Fire, AnyError> {
                        Ok(Fire::Done)
                    }
                },
                "takes 1 parameter(s)",
            ),
            (
                parse_quote! {
                    async fn lapse<S>(ctx: JobContext<'_, S>, job: &FiringJob<Lapse>) -> Result<Fire, AnyError> {
                        Ok(Fire::Done)
                    }
                },
                "is generic",
            ),
            (
                parse_quote! {
                    async fn lapse(ctx: JobContext<'_, App>, job: &FiringJob<Lapse>) {}
                },
                "returns nothing",
            ),
        ]);
    }

    #[test]
    fn each_wrong_parameter_or_return_type_says_what_is_expected_and_what_was_found() {
        assert_each_refused([
            (
                parse_quote! {
                    async fn lapse(ctx: &mut SqlTransaction, job: &FiringJob<Lapse>) -> Result<Fire, AnyError> {
                        Ok(Fire::Done)
                    }
                },
                "its first parameter is not the context",
            ),
            (
                parse_quote! {
                    async fn lapse(ctx: Vec<App>, job: &FiringJob<Lapse>) -> Result<Fire, AnyError> {
                        Ok(Fire::Done)
                    }
                },
                "its first parameter is not the context",
            ),
            (
                parse_quote! {
                    async fn lapse(ctx: JobContext<'_, App>, job: FiringJob<Lapse>) -> Result<Fire, AnyError> {
                        Ok(Fire::Done)
                    }
                },
                "its second parameter is not `&FiringJob<Lapse>`",
            ),
            (
                parse_quote! {
                    async fn lapse(ctx: JobContext<'_, App>, job: &mut FiringJob<Lapse>) -> Result<Fire, AnyError> {
                        Ok(Fire::Done)
                    }
                },
                "its second parameter is not `&FiringJob<Lapse>`",
            ),
            (
                parse_quote! {
                    async fn lapse(ctx: JobContext<'_, App>, job: &FiringJob<Remind>) -> Result<Fire, AnyError> {
                        Ok(Fire::Done)
                    }
                },
                "its second parameter is not `&FiringJob<Lapse>`",
            ),
            (
                parse_quote! {
                    async fn lapse(ctx: JobContext<'_, App>, job: &FiringJob<Lapse>) -> Result<(), AnyError> {
                        Ok(())
                    }
                },
                "it does not return `Result<Fire, AnyError>`",
            ),
            (
                parse_quote! {
                    async fn lapse(ctx: JobContext<'_, App>, job: &FiringJob<Lapse>) -> Fire {
                        Fire::Done
                    }
                },
                "it does not return `Result<Fire, AnyError>`",
            ),
        ]);
    }

    #[test]
    fn each_attribute_of_the_shared_cases_gives_the_name_the_cli_reads_from_it() {
        let cases = GIVEN_NAME_CASES
            .iter()
            .filter(|case| case.kind == StoredNameKind::Job);
        for case in cases {
            let attribute = case.parsed().expect(case.attribute);
            let args = match &attribute.meta {
                syn::Meta::Path(_) => JobArgs::default(),
                _ => attribute.parse_args::<JobArgs>().expect(case.attribute),
            };
            let given = args.name.map(|name| name.value());
            assert_eq!(given.as_deref(), case.given, "{}", case.attribute);
        }
    }

    #[test]
    fn an_unknown_or_repeated_argument_is_refused() {
        let unknown = syn::parse2::<JobArgs>(quote!(when = "1h"))
            .err()
            .expect("refused");
        assert!(unknown.to_string().contains("takes `name"), "{unknown}");
        let twice = syn::parse2::<JobArgs>(quote!(name = "a", name = "b"))
            .err()
            .expect("refused");
        assert!(twice.to_string().contains("given twice"), "{twice}");
    }

    #[test]
    fn every_is_emitted_only_when_given_and_beside_the_other_arguments() {
        let defaulted = build(&JobArgs::default(), &lapse_hold()).to_string();
        assert!(!defaulted.contains("fn every"), "{defaulted}");
        let given: JobArgs =
            parse_quote!(isolation = Serializable, every = "15m", name = "hold.lapse");
        let expanded = build(&given, &lapse_hold()).to_string();
        assert!(!expanded.contains("compile_error"), "{expanded}");
        assert!(expanded.contains("from_secs (900"), "{expanded}");
        assert!(expanded.contains("\"hold.lapse\""), "{expanded}");
        assert!(expanded.contains("Serializable"), "{expanded}");
    }

    #[test]
    fn every_reads_a_whole_number_and_one_unit() {
        for (spelling, secs) in [
            ("30s", 30),
            ("1m", 60),
            ("15m", 900),
            ("1h", 3_600),
            ("1d", 86_400),
            ("366d", 366 * 86_400),
            ("3600s", 3_600),
        ] {
            assert_eq!(
                every_secs(&LitStr::new(spelling, Span::call_site())).ok(),
                Some(secs)
            );
        }
    }

    #[test]
    fn every_refuses_what_is_not_a_whole_number_and_one_unit_in_bounds() {
        for spelling in [
            "",
            "m",
            "1",
            "1w",
            "1.5s",
            "-1m",
            "+1m",
            " 1m",
            "1 m",
            "1M",
            "0s",
            "0d",
            "367d",
            "31622401s",
            "99999999999999999999s",
            "18446744073709551615d",
            "١m",
        ] {
            let refused = every_secs(&LitStr::new(spelling, Span::call_site()))
                .expect_err(spelling)
                .to_string();
            assert!(
                refused.contains("\"30s\", \"1m\", \"15m\", \"1h\" or \"1d\""),
                "{refused}"
            );
            assert!(refused.contains("366 days"), "{refused}");
        }
    }

    #[test]
    fn a_bad_every_refuses_the_job_and_keeps_the_function() {
        let bad: JobArgs = parse_quote!(every = "0s");
        let refused = refusal(&bad, &lapse_hold());
        assert!(refused.contains("`0s` is not an interval"), "{refused}");
    }

    #[test]
    fn a_path_qualified_signature_is_a_job_function() {
        let item: ItemFn = parse_quote! {
            async fn lapse(
                mut ctx: fundamental::jobs::JobContext<'_, crate::App>,
                job: &fundamental::jobs::FiringJob<self::Lapse>,
            ) -> ::core::result::Result<fundamental::jobs::Fire, fundamental::core::AnyError> {
                Ok(Fire::Done)
            }
        };
        let expanded = build(&JobArgs::default(), &item).to_string();
        assert!(!expanded.contains("compile_error"), "{expanded}");
        assert!(expanded.contains("JobFunction for Lapse"), "{expanded}");
    }
}
