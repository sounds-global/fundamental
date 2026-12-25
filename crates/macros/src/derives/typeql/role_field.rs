//! One role field of a `#[derive(Relation)]` struct: the role, who plays it, and its checks.

use proc_macro2::{Span, TokenStream};
use quote::{quote, quote_spanned};
use syn::ext::IdentExt as _;
use syn::meta::ParseNestedMeta;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned as _;
use syn::{Field, Ident, LitStr, Meta, Path, Token, parenthesized, token};

use super::field_shape::FieldShape;
use super::label::{checked_label, to_kebab_case};

/// A field marked `#[relation(role(Player))]`: it holds the id of each `Player` in the role.
pub(super) struct RoleField<'a> {
    pub(super) ident: &'a Ident,
    field: &'a Field,
    shape: FieldShape<'a>,
    player: Path,
    name: String,
    name_span: Span,
}

/// What the `#[relation(...)]` of a role field says, before it is checked.
#[derive(Default)]
struct RoleAttrs {
    /// The span of `role`, and the players it names.
    role: Option<(Span, Vec<Path>)>,
    name: Option<LitStr>,
}

impl RoleAttrs {
    fn take(&mut self, meta: &ParseNestedMeta<'_>) -> syn::Result<()> {
        if meta.path.is_ident("role") {
            let mut players = Vec::new();
            if meta.input.peek(token::Paren) {
                let content;
                parenthesized!(content in meta.input);
                players.extend(Punctuated::<Path, Token![,]>::parse_terminated(&content)?);
            }
            self.role = Some((meta.path.span(), players));
        } else if meta.path.is_ident("name") {
            self.name = Some(meta.value()?.parse()?);
        } else {
            return Err(meta.error(
                "a role field takes `role(Player)` and `name = \"…\"` only: a role holds \
                 players, not values, so it cannot be an `id`, `unique` or constrained",
            ));
        }
        Ok(())
    }

    /// The one entity the role names as its player.
    fn player(self, field: &Ident) -> syn::Result<Path> {
        let (span, players) = self.role.unwrap_or_else(|| (field.span(), Vec::new()));
        let mut players = players.into_iter();
        let Some(player) = players.next() else {
            return Err(syn::Error::new(
                span,
                format!(
                    "name the entity that plays `{field}`: `#[relation(role(Player))]`, where \
                     `Player` is the `#[derive(Entity)]` struct whose id this field holds"
                ),
            ));
        };
        if let Some(second) = players.next() {
            return Err(syn::Error::new_spanned(
                second,
                format!(
                    "one entity type plays a role, and `{field}` names several: declare one \
                     role field for each player type"
                ),
            ));
        }
        Ok(player)
    }
}

impl<'a> RoleField<'a> {
    /// Whether a `#[relation(...)]` of `field` says `role`.
    pub(super) fn is_role(field: &Field) -> bool {
        field
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("relation"))
            .filter_map(|attr| {
                attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                    .ok()
            })
            .flatten()
            .any(|meta| meta.path().is_ident("role"))
    }

    /// Reads the role `field` declares.
    pub(super) fn parse(field: &'a Field) -> syn::Result<Self> {
        let ident = field.ident.as_ref().ok_or_else(|| {
            syn::Error::new_spanned(
                field,
                "Relation can only be derived for a struct with named fields",
            )
        })?;
        let mut attrs = RoleAttrs::default();
        for attr in &field.attrs {
            if attr.path().is_ident("relation") {
                attr.parse_nested_meta(|meta| attrs.take(&meta))?;
            }
        }
        let (name, name_span) = match &attrs.name {
            Some(given) => (given.value(), given.span()),
            None => (to_kebab_case(&ident.unraw().to_string()), ident.span()),
        };
        checked_label(&name, name_span)?;
        Ok(Self {
            ident,
            field,
            shape: FieldShape::of(&field.ty)?,
            player: attrs.player(ident)?,
            name,
            name_span,
        })
    }

    /// The role's name, and where it was written.
    pub(super) fn name(&self) -> (&str, Span) {
        (&self.name, self.name_span)
    }

    /// The field's name, by which an entity names the role it plays.
    pub(super) fn field_name(&self) -> String {
        self.ident.unraw().to_string()
    }

    /// The `Role` the relation relates for this field.
    pub(super) fn role(&self, core: &TokenStream) -> TokenStream {
        let name = &self.name;
        let cardinality = self.shape.cardinality(core);
        quote! {
            #core::model::typeql::Role {
                name: #name,
                specialises: ::core::option::Option::None,
                is_abstract: false,
                cardinality: #cardinality,
            }
        }
    }

    /// The `RolePlayer` of this role: the player's entity type and its key.
    pub(super) fn player(&self, core: &TokenStream) -> TokenStream {
        let name = &self.name;
        let player = &self.player;
        let entity = quote!(<#player as #core::model::TypeqlEntity>::TYPE);
        let message = format!(
            "`{}` owns no `@key` attribute a player is found by: the player of a role is an \
             entity with an `#[entity(id)]` field",
            self.player_name()
        );
        quote! {
            #core::model::typeql::RolePlayer {
                role: #name,
                entity: #entity.label,
                key: match #entity.key() {
                    ::core::option::Option::Some(key) => key,
                    ::core::option::Option::None => ::core::panic!(#message),
                },
            }
        }
    }

    /// The statement that hands the id of each player in this role to `visit`.
    pub(super) fn visit(&self, core: &TokenStream) -> TokenStream {
        let field = self.ident;
        let name = &self.name;
        let to_value = quote!(#core::model::typeql::OwnedField::to_value);
        match self.shape {
            FieldShape::One(_) => quote!(visit(#name, #to_value(&self.#field));),
            FieldShape::Optional(_) => quote! {
                if let ::core::option::Option::Some(id) = &self.#field {
                    visit(#name, #to_value(id));
                }
            },
            FieldShape::Set(_) => quote! {
                for id in &self.#field {
                    visit(#name, #to_value(id));
                }
            },
        }
    }

    /// The field initialiser that takes this role's players from `players`.
    pub(super) fn taken(&self) -> TokenStream {
        let field = self.ident;
        let name = &self.name;
        let method = match self.shape {
            FieldShape::One(_) => quote!(one),
            FieldShape::Optional(_) => quote!(optional),
            FieldShape::Set(_) => quote!(set),
        };
        quote!(#field: players.#method(#name)?)
    }

    /// The compile-time checks: the field holds the player's id, and the player declares that
    /// it plays this role of the relation `relation`, labelled `label`.
    pub(super) fn checks(&self, core: &TokenStream, relation: &Ident, label: &str) -> TokenStream {
        let player = &self.player;
        let value = self.shape.value();
        let name = &self.name;
        let field = self.ident;
        let holds_id = quote_spanned! {self.field.ty.span()=>
            {
                const fn holds_the_id_of_its_player<Id: #core::model::typeql::PlayerId<#player>>() {}
                holds_the_id_of_its_player::<#value>();
            }
        };
        let player_name = self.player_name();
        let message = format!(
            "`{player_name}` does not declare that it plays `{relation}::{field}`: add \
             `#[entity(plays({relation}::{field}))]` to `{player_name}`"
        );
        let plays = quote_spanned! {self.player.span()=>
            ::core::assert!(
                <#player as #core::model::TypeqlEntity>::TYPE.plays_role(#label, #name),
                #message
            );
        };
        quote!(#holds_id #plays)
    }

    /// The player's type as the developer wrote it.
    fn player_name(&self) -> String {
        let player = &self.player;
        quote!(#player).to_string().replace(' ', "")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use syn::parse_quote;

    fn field(tokens: Field) -> Field {
        tokens
    }

    fn refusal(field: &Field) -> String {
        RoleField::parse(field).err().expect("refused").to_string()
    }

    #[test]
    fn a_field_is_a_role_when_its_attribute_says_so() {
        assert!(RoleField::is_role(&field(parse_quote!(
            #[relation(role(Person))]
            employee: Uuid
        ))));
        assert!(RoleField::is_role(&field(parse_quote!(
            #[relation(name = "boss", role)]
            employer: Uuid
        ))));
    }

    #[test]
    fn a_field_with_other_attributes_is_no_role() {
        assert!(!RoleField::is_role(&field(parse_quote!(since: i64))));
        assert!(!RoleField::is_role(&field(parse_quote!(
            #[relation(unique, range(min = -5), values("a", 1))]
            since: i64
        ))));
        assert!(!RoleField::is_role(&field(parse_quote!(
            #[entity(role(Person))]
            since: i64
        ))));
    }

    #[test]
    fn a_role_is_named_by_its_field_in_kebab_case() {
        let field = field(parse_quote!(
            #[relation(role(Person))]
            team_lead: Uuid
        ));
        let role = RoleField::parse(&field).expect("read");
        assert_eq!(role.name().0, "team-lead");
        assert_eq!(role.field_name(), "team_lead");
        assert_eq!(role.player_name(), "Person");
    }

    #[test]
    fn a_given_name_is_the_roles_name_and_the_field_keeps_its_own() {
        let field = field(parse_quote!(
            #[relation(role(crate::people::Person), name = "boss")]
            r#employer: Uuid
        ));
        let role = RoleField::parse(&field).expect("read");
        assert_eq!(role.name().0, "boss");
        assert_eq!(role.field_name(), "employer");
        assert_eq!(role.player_name(), "crate::people::Person");
    }

    #[test]
    fn a_role_with_no_player_is_refused_with_what_to_write() {
        let bare = field(parse_quote!(
            #[relation(role)]
            employee: Uuid
        ));
        let refused = refusal(&bare);
        assert!(
            refused.contains("name the entity that plays `employee`"),
            "{refused}"
        );
        assert!(refused.contains("#[relation(role(Player))]"), "{refused}");
        let empty = field(parse_quote!(
            #[relation(role())]
            employee: Uuid
        ));
        assert_eq!(refusal(&empty), refused);
    }

    #[test]
    fn a_role_with_two_players_is_refused() {
        let field = field(parse_quote!(
            #[relation(role(Person, Company))]
            employer: Uuid
        ));
        let refused = refusal(&field);
        assert!(
            refused.contains("one entity type plays a role"),
            "{refused}"
        );
    }

    #[test]
    fn a_role_cannot_be_an_id_or_constrained() {
        let field = field(parse_quote!(
            #[relation(role(Person), id)]
            employee: Uuid
        ));
        let refused = refusal(&field);
        assert!(
            refused.contains("a role holds players, not values"),
            "{refused}"
        );
    }

    #[test]
    fn a_role_name_typeql_reserves_is_refused() {
        let field = field(parse_quote!(
            #[relation(role(Person))]
            r#match: Uuid
        ));
        let refused = refusal(&field);
        assert!(
            refused.contains("`match` cannot be a TypeQL label"),
            "{refused}"
        );
    }

    #[test]
    fn a_list_of_players_is_refused_for_a_set() {
        let field = field(parse_quote!(
            #[relation(role(Person))]
            witnesses: Vec<Uuid>
        ));
        let refused = refusal(&field);
        assert!(refused.contains("BTreeSet<T>"), "{refused}");
    }
}
