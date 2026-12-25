//! One role field of a `#[derive(Relation)]` struct: the role, who plays it, and its checks.

use proc_macro2::{Span, TokenStream};
use quote::{quote, quote_spanned};
use syn::ext::IdentExt as _;
use syn::meta::ParseNestedMeta;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned as _;
use syn::{Field, Ident, LitStr, Path, Token, parenthesized, token};

use super::field_shape::FieldShape;
use super::label::{checked_label, to_kebab_case};
use super::owner::Owner;
use super::plays_role::PlaysRole;
use super::super_field::SuperField;

/// A field marked `#[relation(role(Player))]`: it holds the id of each `Player` in the role.
pub(super) struct RoleField<'a> {
    pub(super) ident: &'a Ident,
    field: &'a Field,
    shape: FieldShape<'a>,
    pub(super) player: Path,
    name: String,
    name_span: Span,
    /// Where `abstract` is written, when only a role that specialises this one takes players.
    is_abstract: Option<Span>,
    /// The supertype's role this one specialises, with the path that names it.
    specialises: Option<(Path, PlaysRole)>,
    /// The name the role had before it was renamed.
    was: Option<LitStr>,
}

/// What the `#[relation(...)]` of a role field says, before it is checked.
#[derive(Default)]
struct RoleAttrs {
    /// The span of `role`, and the players it names.
    role: Option<(Span, Vec<Path>)>,
    name: Option<LitStr>,
    is_abstract: Option<Span>,
    specialises: Option<Path>,
    was: Option<LitStr>,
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
        } else if meta.path.is_ident("abstract") {
            self.is_abstract = Some(meta.path.span());
        } else if meta.path.is_ident("specialises") {
            self.specialises = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("was") {
            let was: LitStr = meta.value()?.parse()?;
            checked_label(&was.value(), was.span())?;
            self.was = Some(was);
        } else {
            return Err(meta.error(
                "a role field takes `role(Player)`, `name = \"…\"`, `was = \"…\"`, `abstract` \
                 and `specialises = Supertype::role` only: a role holds players, not values, so \
                 it cannot be an `id`, `unique` or constrained",
            ));
        }
        Ok(())
    }

    /// The one entity the role names as its player.
    fn player(&mut self, field: &Ident) -> syn::Result<Path> {
        let (span, players) = self
            .role
            .take()
            .unwrap_or_else(|| (field.span(), Vec::new()));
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

    /// The supertype's role `specialises` names, as `Supertype::role`.
    fn specialised(&mut self, field: &Ident) -> syn::Result<Option<(Path, PlaysRole)>> {
        let Some(path) = self.specialises.take() else {
            return Ok(None);
        };
        let Some(role) = PlaysRole::named(&path) else {
            return Err(syn::Error::new_spanned(
                &path,
                format!(
                    "`specialises` names the role `{field}` narrows as `Supertype::role`: the \
                     supertype relation's type, then the field of it marked \
                     `#[relation(role(...))]`"
                ),
            ));
        };
        Ok(Some((path, role)))
    }
}

impl<'a> RoleField<'a> {
    /// Whether a `#[relation(...)]` of `field` says `role`.
    pub(super) fn is_role(field: &Field) -> bool {
        Owner::Relation.says(field, "role")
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
            is_abstract: attrs.is_abstract,
            specialises: attrs.specialised(ident)?,
            was: attrs.was,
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

    /// Where `specialises` names a supertype's role, when the role specialises one.
    pub(super) fn specialises(&self) -> Option<Span> {
        self.specialises.as_ref().map(|(path, _)| path.span())
    }

    /// The `Role` the relation `relation` relates for this field.
    pub(super) fn role(&self, core: &TokenStream, relation: &Ident) -> TokenStream {
        let name = &self.name;
        let cardinality = self.shape.cardinality(core);
        let is_abstract = self.is_abstract.is_some();
        let specialises = self.specialises.as_ref().map_or_else(
            || quote!(::core::option::Option::None),
            |(path, role)| {
                let supertype = role.relation();
                let model = quote!(<#supertype as #core::model::TypeqlRelation>);
                let field = role.field().unraw().to_string();
                let message = format!(
                    "`{written}` is no role: `specialises` on `{relation}::{own}` names a field \
                     of a supertype of `{relation}` marked `#[relation(role(...))]`, and that \
                     relation has no such field `{named}`",
                    written = role.written(),
                    own = self.ident,
                    named = role.field(),
                );
                quote_spanned! {path.span()=>
                    match #core::model::typeql::Plays::of_field(
                        &#model::TYPE,
                        #model::ROLE_FIELDS,
                        #field,
                    ) {
                        ::core::option::Option::Some(plays) => {
                            ::core::option::Option::Some(plays.role)
                        }
                        ::core::option::Option::None => ::core::panic!(#message),
                    }
                }
            },
        );
        quote! {
            #core::model::typeql::Role {
                name: #name,
                specialises: #specialises,
                is_abstract: #is_abstract,
                cardinality: #cardinality,
            }
        }
    }

    /// The `RolePlayer` of this role of the relation labelled `relation`: the player's entity
    /// type and its key, which a subtype inherits from above.
    pub(super) fn player(&self, core: &TokenStream, relation: &str) -> TokenStream {
        let name = &self.name;
        let player = &self.player;
        let is_abstract = self.is_abstract.is_some();
        let model = quote!(<#player as #core::model::TypeqlEntity>);
        let message = format!(
            "`{}` owns no `@key` attribute a player is found by: the player of a role is an \
             entity with an `#[entity(id)]` field",
            self.player_name()
        );
        quote! {
            #core::model::typeql::RolePlayer {
                role: #name,
                relation: #relation,
                is_abstract: #is_abstract,
                entity: #model::TYPE.label,
                key: match #model::TYPE.key_in(#model::ANCESTORS) {
                    ::core::option::Option::Some(key) => key,
                    ::core::option::Option::None => ::core::panic!(#message),
                },
            }
        }
    }

    /// The rename of this role, as the name it had and the name it has, when it says `was`.
    pub(super) fn renamed(&self) -> Option<TokenStream> {
        let was = self.was.as_ref()?;
        let name = &self.name;
        Some(quote!((#was, #name)))
    }

    /// The field of the relation's roles struct that names this role, typed by the id its
    /// players are found by.
    pub(super) fn handle(&self, core: &TokenStream) -> TokenStream {
        let ident = self.ident;
        let vis = &self.field.vis;
        let value = self.shape.value();
        let doc = format!("The model's `{ident}` role.");
        quote! {
            #[doc = #doc]
            #vis #ident: #core::model::typeql::RoleHandle<#value>
        }
    }

    /// The initialiser of that field: the handle on the `index`th player of `relation`.
    pub(super) fn handle_placed(
        &self,
        core: &TokenStream,
        relation: &Ident,
        index: usize,
    ) -> TokenStream {
        let ident = self.ident;
        quote! {
            #ident: #core::model::typeql::RoleHandle::new(
                <#relation as #core::model::TypeqlRelation>::PLAYERS[#index],
            )
        }
    }

    /// The supertypes of the entity that plays this role.
    pub(super) fn player_ancestors(&self, core: &TokenStream) -> TokenStream {
        let player = &self.player;
        quote!(<#player as #core::model::TypeqlEntity>::ANCESTORS)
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

    /// The compile-time checks: the field holds the player's id, and the player plays this
    /// role of the relation `relation`, labelled `label`: it declares so, or a supertype of it
    /// does. An abstract role takes no player itself, so nobody has to declare it.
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
        if self.is_abstract.is_some() {
            return holds_id;
        }
        let player_name = self.player_name();
        let message = format!(
            "`{player_name}` does not declare that it plays `{relation}::{field}`: add \
             `#[entity(plays({relation}::{field}))]` to `{player_name}`"
        );
        let model = quote!(<#player as #core::model::TypeqlEntity>);
        let plays = quote_spanned! {self.player.span()=>
            ::core::assert!(
                #model::TYPE.plays_role_in(#model::ANCESTORS, #label, #name),
                #message
            );
        };
        quote!(#holds_id #plays)
    }

    /// The compile-time checks of a role, the `index`th of `relation`, that specialises one of
    /// the supertype `parent` embeds: the role is one `relation` inherits, its player is the
    /// inherited role's or a subtype of it, and it allows no count that role does not.
    pub(super) fn specialising_checks(
        &self,
        core: &TokenStream,
        relation: &Ident,
        parent: &SuperField<'_>,
        index: usize,
    ) -> Option<TokenStream> {
        let (path, role) = self.specialises.as_ref()?;
        let typeql = quote!(#core::model::typeql);
        let supertype = role.relation();
        let named = quote!(<#supertype as #core::model::TypeqlRelation>);
        let above = parent.model(core);
        let player = &self.player;
        let player_model = quote!(<#player as #core::model::TypeqlEntity>);
        let cardinality = self.shape.cardinality(core);
        let messages = self.specialising_messages(relation, parent, role);
        let [no_supertype, not_inherited, other_player, wider] = &messages;
        Some(quote_spanned! {path.span()=>
            {
                let ::core::option::Option::Some(specialised) =
                    <#relation as #core::model::TypeqlRelation>::TYPE.relates[#index].specialises
                else {
                    ::core::panic!(#not_inherited)
                };
                ::core::assert!(
                    #above::TYPE.is_or_descends_from(#above::ANCESTORS, #named::TYPE.label),
                    #no_supertype
                );
                let ::core::option::Option::Some(inherited) =
                    #typeql::RolePlayer::of_role(#above::PLAYERS, specialised)
                else {
                    ::core::panic!(#not_inherited)
                };
                ::core::assert!(
                    #player_model::TYPE
                        .is_or_descends_from(#player_model::ANCESTORS, inherited.entity),
                    #other_player
                );
                let ::core::option::Option::Some(role) = #named::TYPE.role(specialised) else {
                    ::core::panic!(#not_inherited)
                };
                ::core::assert!(#cardinality.is_within(role.cardinality), #wider);
            }
        })
    }

    /// What the checks of a specialising role say when they fail: the named relation is no
    /// supertype, the role is not inherited, its player is another's, it allows more.
    fn specialising_messages(
        &self,
        relation: &Ident,
        parent: &SuperField<'_>,
        role: &PlaysRole,
    ) -> [String; 4] {
        let field = self.ident;
        let written = role.written();
        let supertype = written
            .rsplit_once("::")
            .map_or("", |(relation, _)| relation);
        let embedded = parent.written();
        let player = self.player_name();
        [
            format!(
                "`{supertype}` is no supertype of `{relation}`: `specialises` on \
                 `{relation}::{field}` names a role of `{embedded}`, which `{relation}` embeds \
                 with `#[relation(sub)]`, or of a relation above it"
            ),
            format!(
                "`{relation}` does not inherit `{written}`: a relation between it and \
                 `{supertype}` specialises that role already. Name the role that one declares \
                 in `specialises` on `{relation}::{field}`"
            ),
            format!(
                "`{player}` cannot play `{relation}::{field}`: a role that specialises \
                 `{written}` is played by that role's player or a subtype of it. Name one in \
                 `role(...)`"
            ),
            format!(
                "`{relation}::{field}` may hold a number of players that `{written}` may not, \
                 and its players count as that role's: give it the shape of the supertype's \
                 field, or a narrower one (bare where that one is an `Option` or a set, an \
                 `Option` where it is a set)"
            ),
        ]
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
