//! `#[typeql::function]`: a TypeDB function as a Rust signature with a TypeQL body.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::parse::Parser as _;
use syn::{
    Block, Error, Expr, FnArg, Ident, ItemFn, LitStr, Macro, Pat, Path, Result, ReturnType,
    Signature, Stmt, Type,
};

use super::body::Body;
use super::check::returned;
use super::paths::typeql_path;
use super::shape::{Answers, Shape};

/// One argument of the function.
struct Argument {
    name: Ident,
    /// The type without a leading `&`: what names the TypeQL type.
    held: Type,
    by_reference: bool,
}

/// Expands `#[typeql::function]`.
pub(crate) fn expand_function(
    options: proc_macro::TokenStream,
    item: proc_macro::TokenStream,
) -> proc_macro::TokenStream {
    syn::parse(item)
        .and_then(|item| expand(options.into(), &item))
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand(options: TokenStream, item: &ItemFn) -> Result<TokenStream> {
    let name = named(options)?.unwrap_or_else(|| item.sig.ident.to_string());
    let arguments = arguments(&item.sig)?;
    let shape = Shape::of(&item.sig.output)?;
    let written = body_macro(&item.block)?;
    let body = Body::of(written.tokens.clone(), false)?;
    unreserved(&arguments, &body)?;
    checked(&name, &arguments, &shape, &body)?;

    let registered = registered(item, &name, &arguments, (&shape, &body));
    let used = used(&item.sig.output, &shape, &written.path);
    let call = call(item, &name, &arguments, &shape);
    Ok(quote! {
        #registered
        #used
        #call
    })
}

/// The type named as the function, and the definition it registers.
fn registered(
    item: &ItemFn,
    name: &str,
    arguments: &[Argument],
    (shape, body): (&Shape, &Body),
) -> TokenStream {
    let typeql = typeql_path();
    let (ident, visibility) = (&item.sig.ident, &item.vis);
    let variables = arguments.iter().map(|argument| argument.name.to_string());
    let taken = arguments.iter().map(|argument| &argument.held);
    let (types, parts) = (&shape.types, &body.parts);
    let stream = shape.answers == Answers::Many;
    let summary = format!(
        "The TypeDB function `{name}`: what a schema registers, and what `{{{ident}}}` names \
         in `typeql!`."
    );
    quote! {
        #[doc = #summary]
        #[allow(non_camel_case_types, clippy::empty_enum)]
        #visibility enum #ident {}

        impl #typeql::TypeqlFunction for #ident {
            const NAME: &'static str = #name;

            fn definition() -> ::std::string::String {
                #typeql::function_definition(
                    #name,
                    &[#((#variables, <#taken as #typeql::FunctionArg<_>>::TYPE)),*],
                    (&[#(<#types as #typeql::FunctionType<_>>::TYPE),*], #stream),
                    &[#(#parts),*],
                )
            }
        }
    }
}

/// The `async fn` that calls the function on a pool or a transaction.
fn call(item: &ItemFn, name: &str, arguments: &[Argument], shape: &Shape) -> TokenStream {
    let typeql = typeql_path();
    let (attributes, visibility, ident) = (&item.attrs, &item.vis, &item.sig.ident);
    let parameters = &item.sig.inputs;
    let handed = arguments.iter().map(|argument| {
        let name = &argument.name;
        if argument.by_reference {
            quote!(#name)
        } else {
            quote!(&#name)
        }
    });
    let (output, run) = (shape.output(), shape.run());
    quote! {
        #(#attributes)*
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = "What running the call refuses, and what reading its answer refuses."]
        #visibility async fn #ident(
            on: &impl #typeql::QueryExecutor,
            #parameters
        ) -> #typeql::TypeqlResult<#output> {
            let call = #typeql::FunctionCall::new(#name);
            #(let call = #typeql::FunctionArg::pass(#handed, call);)*
            #run
        }
    }
}

/// Uses what the signature and the body name and the generated code does not: the `Stream<T>`
/// of the return type, held to the adapter's own, and the `typeql!` of the body, held to a
/// macro that makes a query. Without it both imports would be reported unused, and another
/// `Stream` or another `typeql!` would pass unseen.
fn used(output: &ReturnType, shape: &Shape, written: &Path) -> TokenStream {
    let typeql = typeql_path();
    let stream = match output {
        ReturnType::Type(_, declared) if shape.answers == Answers::Many => {
            let one = shape.one();
            Some(quote! {
                const _: fn(
                    ::core::marker::PhantomData<#declared>,
                ) -> ::core::marker::PhantomData<#typeql::Stream<#one>> = |declared| declared;
            })
        }
        _ => None,
    };
    quote! {
        #stream
        const _: fn() -> #typeql::TypedQuery = || #written! { match $instance isa $kind; };
    }
}

/// The name the attribute gives the function: `name = "…"`, or none.
fn named(options: TokenStream) -> Result<Option<String>> {
    let mut name: Option<LitStr> = None;
    syn::meta::parser(|meta| {
        if meta.path.is_ident("name") {
            name = Some(meta.value()?.parse()?);
            Ok(())
        } else {
            Err(meta.error("expected `name = \"…\"`"))
        }
    })
    .parse2(options)?;
    Ok(name.map(|name| name.value()))
}

fn arguments(signature: &Signature) -> Result<Vec<Argument>> {
    let plain = signature.asyncness.is_none()
        && signature.generics.params.is_empty()
        && signature.generics.where_clause.is_none()
        && signature.variadic.is_none();
    if !plain {
        return Err(Error::new_spanned(
            signature,
            "a TypeDB function is a plain `fn`: not `async`, and with no generic parameter; \
             the function generated from it is `async`",
        ));
    }
    signature.inputs.iter().map(argument).collect()
}

fn argument(input: &FnArg) -> Result<Argument> {
    let unnamed = || {
        Error::new_spanned(
            input,
            "an argument is `name: Type`: its name is the variable the body uses, `$name`",
        )
    };
    let FnArg::Typed(typed) = input else {
        return Err(unnamed());
    };
    let Pat::Ident(pattern) = &*typed.pat else {
        return Err(unnamed());
    };
    let name = pattern.ident.clone();
    if pattern.subpat.is_some() || name.to_string().starts_with('_') {
        return Err(Error::new_spanned(
            &typed.pat,
            "an argument's name is the variable the body uses, `$name`: a TypeQL variable \
             starts with a letter",
        ));
    }
    let (held, by_reference) = match &*typed.ty {
        Type::Reference(reference) => ((*reference.elem).clone(), true),
        owned => (owned.clone(), false),
    };
    Ok(Argument {
        name,
        held,
        by_reference,
    })
}

/// The `typeql!` that is the whole body.
fn body_macro(block: &Block) -> Result<&Macro> {
    let written = match block.stmts.as_slice() {
        [Stmt::Macro(statement)] => Some(&statement.mac),
        [Stmt::Expr(Expr::Macro(expression), _)] => Some(&expression.mac),
        _ => None,
    };
    written
        .filter(|written| {
            let last = written.path.segments.last();
            last.is_some_and(|last| last.ident == "typeql")
        })
        .ok_or_else(|| {
            Error::new_spanned(
                block,
                "the body of a TypeDB function is one `typeql! { … }`: its stages, ending in \
                 a `return`",
            )
        })
}

/// Refuses an argument named as a variable a `{Type::alive($v)}` of the body names itself.
fn unreserved(arguments: &[Argument], body: &Body) -> Result<()> {
    for argument in arguments {
        let taken = body.reserved.iter().find(|(name, _)| argument.name == name);
        if let Some((_, refusal)) = taken {
            return Err(Error::new(argument.name.span(), refusal));
        }
    }
    Ok(())
}

/// Asks the grammar about the function, and holds its `return` to the Rust return type.
fn checked(name: &str, arguments: &[Argument], shape: &Shape, body: &Body) -> Result<()> {
    let taken: Vec<String> = arguments
        .iter()
        .enumerate()
        .map(|(index, argument)| format!("${}: fundamental_argument_{index}", argument.name))
        .collect();
    let answered: Vec<String> = (0..shape.types.len())
        .map(|index| format!("fundamental_answer_{index}"))
        .collect();
    let answered = match shape.answers {
        Answers::Many => format!("{{ {} }}", answered.join(", ")),
        _ => answered.join(", "),
    };
    let text = format!(
        "fun {name}({}) -> {answered}:\n{}",
        taken.join(", "),
        body.check
    );
    let refuse = |reason: String| Err(Error::new(Span::call_site(), reason));
    let returned = match returned(&text) {
        Ok(returned) => returned,
        Err(refusal) => return refuse(refusal),
    };
    match (shape.answers, returned.stream) {
        (Answers::Many, false) => {
            return refuse(
                "the function is declared to return a `Stream`, and its body returns one \
                 answer: end the body in `return { $x };`, or return an `Option<T>` or a `T`"
                    .to_owned(),
            );
        }
        (Answers::Optional | Answers::One, true) => {
            return refuse(
                "the body returns a stream, `return { … };`: declare the function to return \
                 a `Stream<T>`, or end the body in `return first $x;`"
                    .to_owned(),
            );
        }
        _ => {}
    }
    if returned.answers == shape.types.len() {
        Ok(())
    } else {
        refuse(format!(
            "the function is declared to return {} value(s) an answer, and its body's \
             `return` hands back {}",
            shape.types.len(),
            returned.answers
        ))
    }
}

#[cfg(test)]
mod tests {
    use syn::parse_quote;

    use super::*;

    fn refused(item: &ItemFn) -> String {
        expand(TokenStream::new(), item)
            .expect_err("refused")
            .to_string()
    }

    #[test]
    fn a_function_becomes_a_type_a_definition_and_an_async_call() {
        let item: ItemFn = parse_quote! {
            /// The colleagues of a person.
            pub fn colleagues(person: &Person, since: i64) -> Stream<Person> {
                typeql! {
                    match $e isa {Employment}, links (employee: $person, employee: $c);
                    return { $c };
                }
            }
        };
        let code = expand(TokenStream::new(), &item)
            .expect("expanded")
            .to_string();
        assert!(code.contains("pub enum colleagues { }"), "{code}");
        assert!(
            code.contains("const NAME : & 'static str = \"colleagues\""),
            "{code}"
        );
        assert!(code.contains("pub async fn colleagues"), "{code}");
        assert!(code.contains("(\"person\" , < Person as"), "{code}");
        assert!(
            code.contains("FunctionArg :: pass (person , call)"),
            "{code}"
        );
        assert!(
            code.contains("FunctionArg :: pass (& since , call)"),
            "{code}"
        );
        assert!(
            code.contains("call . stream :: < (Person ,) , _ > (on)"),
            "{code}"
        );
    }

    #[test]
    fn the_schema_name_can_be_given() {
        let item: ItemFn = parse_quote! {
            fn head_count() -> i64 { typeql! { match $p isa person; return count; } }
        };
        let code = expand(quote!(name = "people-count"), &item)
            .expect("expanded")
            .to_string();
        assert!(code.contains("\"people-count\""), "{code}");
        assert!(
            code.contains("call . single :: < (i64 ,) , _ > (on)"),
            "{code}"
        );
    }

    #[test]
    fn a_body_that_is_no_typeql_is_refused() {
        let item: ItemFn = parse_quote! {
            fn f() -> i64 { 3 }
        };
        assert!(refused(&item).contains("one `typeql! { … }`"));
        let item: ItemFn = parse_quote! {
            fn f() -> i64 { typeql! { match $p isa; return count; } }
        };
        assert!(refused(&item).starts_with("this is not TypeQL: "));
    }

    #[test]
    fn a_return_that_is_not_what_the_signature_says_is_refused() {
        let item: ItemFn = parse_quote! {
            fn f() -> Stream<Person> { typeql! { match $p isa person; return first $p; } }
        };
        assert!(refused(&item).contains("declared to return a `Stream`"));
        let item: ItemFn = parse_quote! {
            fn f() -> Option<Person> { typeql! { match $p isa person; return { $p }; } }
        };
        assert!(refused(&item).contains("returns a stream"));
        let item: ItemFn = parse_quote! {
            fn f() -> (String, i64) { typeql! { match $p isa person; return first $p; } }
        };
        assert!(refused(&item).contains("2 value(s)"));
    }

    #[test]
    fn a_body_asks_what_a_soft_delete_does_and_no_argument_takes_the_name_it_uses() {
        let item: ItemFn = parse_quote! {
            fn written(author: &Author) -> Stream<Authorship> {
                typeql! {
                    match $w isa {Authorship}, links ({Authorship::author}: $author);
                    {Authorship::alive($w)};
                    return { $w };
                }
            }
        };
        let code = expand(TokenStream::new(), &item)
            .expect("expanded")
            .to_string();
        assert!(code.contains("QueryPart :: Alive"), "{code}");
        let item: ItemFn = parse_quote! {
            fn written(d_w: &Author) -> Stream<Authorship> {
                typeql! {
                    match $w isa {Authorship}; {Authorship::alive($w)};
                    return { $w };
                }
            }
        };
        assert!(refused(&item).contains("`$d_w` is the name `alive($w)` gives"));
    }

    #[test]
    fn an_async_or_generic_function_and_an_unnamed_argument_are_refused() {
        let item: ItemFn = parse_quote! {
            async fn f() -> i64 { typeql! { match $p isa person; return count; } }
        };
        assert!(refused(&item).contains("plain `fn`"));
        let item: ItemFn = parse_quote! {
            fn f((a, b): (i64, i64)) -> i64 { typeql! { match $p isa person; return count; } }
        };
        assert!(refused(&item).contains("`name: Type`"));
    }
}
