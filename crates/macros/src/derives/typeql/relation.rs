//! `#[derive(Relation)]`: a struct as a TypeDB relation type.

use proc_macro::TokenStream;
use proc_macro2::Span;
use quote::quote;
use syn::spanned::Spanned as _;
use syn::{DeriveInput, LitStr, parse_macro_input};

use super::entity_field::EntityField;
use super::label::{checked_label, to_kebab_case};
use super::owner::Owner;
use super::role_field::RoleField;
use super::super_field::SuperField;
use crate::derives::core_path;

pub(crate) fn derive(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand(&input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// The fields of a relation: the supertype it embeds, if it is a subtype, then the roles it
/// relates and the attributes it owns itself, each in field order.
struct Parts<'a> {
    parent: Option<SuperField<'a>>,
    roles: Vec<RoleField<'a>>,
    owned: Vec<EntityField<'a>>,
}

/// What `#[relation(...)]` says on the struct.
#[derive(Default)]
struct RelationAttrs {
    /// The given label, kept as a literal for its span.
    name: Option<LitStr>,
    /// Where `abstract` is written, when the type has no instances of its own.
    is_abstract: Option<Span>,
}

fn expand(input: &DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let name = &input.ident;
    let named = Owner::Relation.named_fields(input)?;

    let attrs = parse_attrs(input)?;
    let label = match &attrs.name {
        Some(given) => given.value(),
        None => to_kebab_case(&name.to_string()),
    };
    let label_span = attrs
        .name
        .as_ref()
        .map_or_else(|| name.span(), LitStr::span);
    checked_label(&label, label_span)?;

    let (parent, own) = SuperField::split(named, Owner::Relation)?;
    let mut parts = Parts {
        parent,
        roles: Vec::new(),
        owned: Vec::new(),
    };
    for field in own {
        if RoleField::is_role(field) {
            parts.roles.push(RoleField::parse(field)?);
        } else {
            let owned = EntityField::parse(field, &label, Owner::Relation)?;
            parts.owned.push(owned);
        }
    }
    check_roles(input, &parts, attrs.is_abstract)?;
    let key = the_key(&parts.owned)?;

    let core = core_path();
    let type_name = name.to_string();
    let relation = relation_impl(name, &label, &parts, key, &attrs);
    let role_checks = parts
        .roles
        .iter()
        .map(|role| role.checks(&core, name, &label));
    let owned_checks = parts.owned.iter().map(|field| field.checks(&core, name));
    let sub_checks = parts
        .parent
        .as_ref()
        .map(|parent| sub_checks(name, parent, &parts, key, attrs.is_abstract));
    let handle = super::handle::relation(input, &parts.roles, &parts.owned, &core);

    Ok(quote! {
        impl #core::Model for #name {
            const TYPE_NAME: &'static str = #type_name;
        }

        impl #core::model::BoundTo<#core::model::TypeqlDb> for #name {}

        #relation

        const _: () = {
            #(#role_checks)*
            #(#owned_checks)*
            #sub_checks
        };

        #handle
    })
}

/// The compile-time checks of a subtype `name` of `parent`: an abstract one has an abstract
/// supertype, it has one key, no role of its own is named as one it inherits, and each role
/// that specialises another agrees with it.
fn sub_checks(
    name: &syn::Ident,
    parent: &SuperField<'_>,
    parts: &Parts<'_>,
    key: Option<usize>,
    is_abstract: Option<Span>,
) -> proc_macro2::TokenStream {
    let core = &core_path();
    let above = parent.model(core);
    let abstract_check = is_abstract.map(|at| parent.abstract_check(core, name, at));
    let one_key = key.map(|index| {
        let id = parts.owned[index].ident;
        let message = format!(
            "`{name}` inherits the id of its supertype `{}`: remove `#[relation(id)]` from \
             `{id}`",
            parent.written()
        );
        quote::quote_spanned! {id.span()=>
            ::core::assert!(#above::KEY.is_none(), #message);
        }
    });
    let own_names = parts.roles.iter().map(|role| {
        let (role_name, span) = role.name();
        let message = format!(
            "`{name}` inherits a role named `{role_name}`, and `{name}::{field}` would be a \
             second: to narrow the inherited role, give this one another name and mark it \
             `specialises = Supertype::{field}`",
            field = role.ident
        );
        quote::quote_spanned! {span=>
            ::core::assert!(
                #core::model::typeql::RolePlayer::of_role(#above::PLAYERS, #role_name).is_none(),
                #message
            );
        }
    });
    let specialising = parts
        .roles
        .iter()
        .enumerate()
        .filter_map(|(index, role)| role.specialising_checks(core, name, parent, index));
    quote!(#abstract_check #one_key #(#own_names)* #(#specialising)*)
}

/// The `TypeqlRelation` impl of `name`: its type, and its players and values out and back in.
fn relation_impl(
    name: &syn::Ident,
    label: &str,
    parts: &Parts<'_>,
    key: Option<usize>,
    attrs: &RelationAttrs,
) -> proc_macro2::TokenStream {
    let core = &core_path();
    let typeql = quote!(#core::model::typeql);
    let relation_type = type_tokens(name, label, parts, attrs.is_abstract.is_some());
    let ancestors = parts.parent.as_ref().map(|parent| parent.ancestors(core));
    let attributes = parts.owned.iter().map(|field| field.attribute_type(core));
    let role_fields = parts.roles.iter().map(RoleField::field_name);
    let players = players_tokens(name, parts, core);
    let player_ancestors = parts.roles.iter().map(|role| role.player_ancestors(core));
    let key = match (key, &parts.parent) {
        (Some(index), _) => {
            let label = parts.owned[index].label_at(core, index);
            quote!(::core::option::Option::Some(#label))
        }
        (None, Some(parent)) => {
            let above = parent.model(core);
            quote!(#above::KEY)
        }
        (None, None) => quote!(::core::option::Option::None),
    };
    let values = values_impl(parts, core);

    quote! {
        impl #core::model::TypeqlRelation for #name {
            const TYPE: #typeql::RelationType = #relation_type;

            #ancestors

            const ATTRIBUTES: &'static [#typeql::AttributeType] = &[#(#attributes),*];

            const ROLE_FIELDS: &'static [&'static str] = &[#(#role_fields),*];

            const PLAYERS: &'static [#typeql::RolePlayer] = #players;

            const PLAYER_ANCESTORS: &'static [&'static [#typeql::EntityType]] =
                &[#(#player_ancestors),*];

            const KEY: ::core::option::Option<&'static str> = #key;

            #values
        }
    }
}

/// The players of every role of `name`: those of its own roles, then, for a subtype, those of
/// each role it inherits and does not specialise.
fn players_tokens(
    name: &syn::Ident,
    parts: &Parts<'_>,
    core: &proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    let own = parts.roles.iter().map(|role| role.player(core));
    let own = quote!(&[#(#own),*]);
    let Some(parent) = &parts.parent else {
        return own;
    };
    let player = quote!(#core::model::typeql::RolePlayer);
    let above = parent.model(core);
    let relates = quote!(<#name as #core::model::TypeqlRelation>::TYPE.relates);
    let count = parts.roles.len();
    quote! {
        &#player::with_inherited::<{ #count + #player::inherited_len(#above::PLAYERS, #relates) }>(
            #own,
            #above::PLAYERS,
            #relates,
        )
    }
}

/// The `RelationType` of the relation `name`, labelled `label`: its roles, then what it owns.
fn type_tokens(
    name: &syn::Ident,
    label: &str,
    parts: &Parts<'_>,
    is_abstract: bool,
) -> proc_macro2::TokenStream {
    let core = &core_path();
    let sub = SuperField::sub(parts.parent.as_ref(), core);
    let relates = parts.roles.iter().map(|role| role.role(core, name));
    let owns = parts.owned.iter().map(|field| field.owns(core));
    quote! {
        #core::model::typeql::RelationType {
            label: #label,
            sub: #sub,
            is_abstract: #is_abstract,
            relates: &[#(#relates),*],
            owns: &[#(#owns),*],
            plays: &[],
        }
    }
}

/// The methods that hand a relation's players and values out, and build it of them.
fn values_impl(parts: &Parts<'_>, core: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    let typeql = quote!(#core::model::typeql);
    let model = quote!(#core::model::TypeqlRelation);
    let player_visits = parts.roles.iter().map(|role| role.visit(core));
    let owned_visits = parts
        .owned
        .iter()
        .enumerate()
        .map(|(index, field)| field.visit(core, index));
    let players_taken = parts.roles.iter().map(RoleField::taken);
    let owned_taken = parts
        .owned
        .iter()
        .enumerate()
        .map(|(index, field)| field.taken(core, index));
    let embedded = parts.parent.as_ref().map(Embedded::of);
    let (parent_players, parent_owned, specialised, parent_taken) =
        embedded.map_or((None, None, None, None), |embedded| {
            (
                Some(embedded.players(&model)),
                Some(embedded.owned(&model)),
                Some(Embedded::specialised(&model)),
                Some(embedded.taken(&model)),
            )
        });
    // A relation that owns nothing and embeds no supertype never reads `owned`, nor calls its
    // `visit`.
    let (owned, visit) = if parts.owned.is_empty() && parts.parent.is_none() {
        (quote!(_owned), quote!(_visit))
    } else {
        (quote!(owned), quote!(visit))
    };

    quote! {
        fn each_player(&self, visit: &mut dyn ::core::ops::FnMut(&'static str, #typeql::Value)) {
            #parent_players
            #(#player_visits)*
        }

        fn each_owned(&self, #visit: &mut dyn ::core::ops::FnMut(&'static str, #typeql::Value)) {
            #parent_owned
            #(#owned_visits)*
        }

        fn from_parts(
            players: &mut #typeql::RolePlayers,
            #owned: &mut #typeql::OwnedValues,
        ) -> ::core::result::Result<Self, #typeql::DecodeRefusal> {
            #specialised
            ::core::result::Result::Ok(Self { #parent_taken #(#players_taken,)* #(#owned_taken),* })
        }
    }
}

/// The supertype's model a subtype relation embeds, as its methods hand it what it holds.
struct Embedded<'f, 'a> {
    parent: &'f SuperField<'a>,
}

impl<'f, 'a> Embedded<'f, 'a> {
    const fn of(parent: &'f SuperField<'a>) -> Self {
        Self { parent }
    }

    /// The statement that hands out the supertype's players, without those of a role the
    /// subtype specialises: its own field holds them.
    fn players(&self, model: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
        let field = self.parent.ident;
        quote! {
            #model::each_player(&self.#field, &mut |role, id| {
                let specialised = <Self as #model>::TYPE
                    .relates
                    .iter()
                    .any(|own| own.specialises == ::core::option::Option::Some(role));
                if !specialised {
                    visit(role, id);
                }
            });
        }
    }

    /// The statement that hands out what the supertype owns.
    fn owned(&self, model: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
        let field = self.parent.ident;
        quote!(#model::each_owned(&self.#field, visit);)
    }

    /// The statement that lists the players of each specialising role under the role it
    /// specialises too, which is the name the supertype's field takes them by.
    fn specialised(model: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
        quote! {
            for own in <Self as #model>::TYPE.relates {
                if let ::core::option::Option::Some(specialised) = own.specialises {
                    players.also_under(own.name, specialised);
                }
            }
        }
    }

    /// The field initialiser that builds the supertype's model of what is left for it.
    fn taken(&self, model: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
        let field = self.parent.ident;
        let ty = self.parent.ty();
        quote!(#field: <#ty as #model>::from_parts(players, owned)?,)
    }
}

/// The `#[relation(name = "…")]` and `#[relation(abstract)]` on the struct.
fn parse_attrs(input: &DeriveInput) -> syn::Result<RelationAttrs> {
    let mut attrs = RelationAttrs::default();
    for attr in &input.attrs {
        if !attr.path().is_ident("relation") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                attrs.name = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("abstract") {
                attrs.is_abstract = Some(meta.path.span());
            } else {
                return Err(meta
                    .error("unknown `#[relation(...)]` attribute; valid: name = \"…\", abstract"));
            }
            Ok(())
        })?;
    }
    Ok(attrs)
}

/// A relation relates at least one role, its own or inherited, and no two under one name; an
/// abstract role is one of an abstract relation, and a role specialises one of a supertype.
fn check_roles(
    input: &DeriveInput,
    parts: &Parts<'_>,
    is_abstract: Option<Span>,
) -> syn::Result<()> {
    let roles = &parts.roles;
    if roles.is_empty() && parts.parent.is_none() {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "a relation relates at least one role: mark each field that holds a player's id \
             `#[relation(role(Player))]`, naming the entity that plays it",
        ));
    }
    for (index, role) in roles.iter().enumerate() {
        let (name, span) = role.name();
        if roles[..index]
            .iter()
            .any(|earlier| earlier.name().0 == name)
        {
            return Err(syn::Error::new(
                span,
                format!(
                    "two roles of one relation are named `{name}`: name one of them with \
                     `#[relation(role(Player), name = \"…\")]`"
                ),
            ));
        }
        check_role(input, role, parts.parent.is_some(), is_abstract.is_some())?;
    }
    Ok(())
}

/// An abstract `role` is one of an abstract relation, and a role specialises one of a
/// supertype, which the relation then embeds.
fn check_role(
    input: &DeriveInput,
    role: &RoleField<'_>,
    is_subtype: bool,
    is_abstract: bool,
) -> syn::Result<()> {
    let relation = &input.ident;
    let field = role.ident;
    if let Some(span) = role.is_abstract()
        && !is_abstract
    {
        return Err(syn::Error::new(
            span,
            format!(
                "`{field}` is an abstract role, and `{relation}` is not abstract: TypeDB gives \
                 abstract roles to an abstract relation only. Mark `{relation}` \
                 `#[relation(abstract)]`, or remove `abstract` from `{field}`"
            ),
        ));
    }
    if let Some(span) = role.specialises()
        && !is_subtype
    {
        return Err(syn::Error::new(
            span,
            format!(
                "`{field}` specialises a role, and `{relation}` has no supertype to inherit it \
                 from: embed the supertype's model in a field marked `#[relation(sub)]`"
            ),
        ));
    }
    Ok(())
}

/// The index, among the owned fields, of the one marked `#[relation(id)]`, if there is one.
fn the_key(owned: &[EntityField<'_>]) -> syn::Result<Option<usize>> {
    let mut ids = owned.iter().enumerate().filter(|(_, field)| field.id);
    let key = ids.next().map(|(index, _)| index);
    if let Some((_, second)) = ids.next() {
        return Err(syn::Error::new_spanned(
            second.ident,
            "a relation has at most one `#[relation(id)]`: TypeDB keys an instance by one \
             attribute",
        ));
    }
    Ok(key)
}
