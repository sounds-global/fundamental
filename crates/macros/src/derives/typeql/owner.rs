//! Which kind of TypeDB type a derive declares: the one that owns a model's fields.

use proc_macro2::{TokenStream, TokenTree};
use quote::quote;
use syn::{Data, DeriveInput, Field, Fields, FieldsNamed, Meta};

/// The kind of type that owns attributes: an entity or a relation.
#[derive(Clone, Copy)]
pub(super) enum Owner {
    /// A `#[derive(Entity)]` struct.
    Entity,
    /// A `#[derive(Relation)]` struct.
    Relation,
}

impl Owner {
    /// The name of the derive, which is how its messages open.
    pub(super) const fn derive(self) -> &'static str {
        match self {
            Self::Entity => "Entity",
            Self::Relation => "Relation",
        }
    }

    /// The helper attribute its fields are marked with: `entity` or `relation`.
    pub(super) const fn attr(self) -> &'static str {
        match self {
            Self::Entity => "entity",
            Self::Relation => "relation",
        }
    }

    /// The kind with its article, as a message names it.
    pub(super) const fn noun(self) -> &'static str {
        match self {
            Self::Entity => "an entity",
            Self::Relation => "a relation",
        }
    }

    /// The field attributes an owned field takes, for the message that refuses another.
    pub(super) const fn field_attributes(self) -> &'static str {
        match self {
            Self::Entity => {
                "id, sub, unique, name = \"…\", was = \"…\", regex = \"…\", values(…), \
                 range(min = …, max = …), encrypted, encrypted = \"…\", sealing, unsealing"
            }
            Self::Relation => {
                "role(Player), sub, id, unique, name = \"…\", was = \"…\", regex = \"…\", \
                 values(…), range(min = …, max = …), encrypted, encrypted = \"…\", sealing, \
                 unsealing"
            }
        }
    }

    /// The trait the derive implements, whose `TYPE` holds what the model owns.
    pub(super) fn model_trait(self, core: &TokenStream) -> TokenStream {
        match self {
            Self::Entity => quote!(#core::model::TypeqlEntity),
            Self::Relation => quote!(#core::model::TypeqlRelation),
        }
    }

    /// The struct that holds what the derive declares: `EntityType` or `RelationType`.
    pub(super) fn type_struct(self, core: &TokenStream) -> TokenStream {
        match self {
            Self::Entity => quote!(#core::model::typeql::EntityType),
            Self::Relation => quote!(#core::model::typeql::RelationType),
        }
    }

    /// Whether one of `field`'s attributes for this kind says `word` as an item of its own:
    /// `sub` in `#[entity(sub)]`, `role` in `#[relation(name = "boss", role(Person))]`.
    ///
    /// The items are read as tokens, so one that is a Rust keyword (`abstract`) beside it does
    /// not hide it.
    pub(super) fn says(self, field: &Field, word: &str) -> bool {
        field
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident(self.attr()))
            .any(|attr| {
                let Meta::List(list) = &attr.meta else {
                    return false;
                };
                let mut starts = true;
                list.tokens.clone().into_iter().any(|token| {
                    let said = starts && matches!(&token, TokenTree::Ident(ident) if ident == word);
                    starts = matches!(&token, TokenTree::Punct(punct) if punct.as_char() == ',');
                    said
                })
            })
    }

    /// The named fields of a struct with no generics, which is what a model is.
    pub(super) fn named_fields(self, input: &DeriveInput) -> syn::Result<&FieldsNamed> {
        let derive = self.derive();
        if !input.generics.params.is_empty() {
            return Err(syn::Error::new_spanned(
                &input.generics,
                format!(
                    "{derive} cannot be derived for a generic type; {} type is one fixed type",
                    self.noun()
                ),
            ));
        }
        if let Data::Struct(data) = &input.data
            && let Fields::Named(named) = &data.fields
        {
            return Ok(named);
        }
        Err(syn::Error::new_spanned(
            &input.ident,
            format!("{derive} can only be derived for a struct with named fields"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use syn::parse_quote;

    #[test]
    fn a_struct_with_named_fields_is_taken() {
        let input: DeriveInput = parse_quote!(
            struct Employment {
                since: i64,
            }
        );
        let named = Owner::Relation.named_fields(&input).expect("named");
        assert_eq!(named.named.len(), 1);
    }

    #[test]
    fn a_field_says_a_word_that_is_an_item_of_its_attribute() {
        let role: Field = parse_quote!(
            #[relation(name = "boss", role(Person), abstract)]
            employer: Uuid
        );
        assert!(Owner::Relation.says(&role, "role"));
        assert!(Owner::Relation.says(&role, "abstract"));
        assert!(!Owner::Relation.says(&role, "Person"));
        assert!(!Owner::Entity.says(&role, "role"));
    }

    #[test]
    fn a_word_that_is_a_value_is_not_said() {
        let field: Field = parse_quote!(
            #[relation(specialises = Interaction::role, values(sub))]
            viewer: Uuid
        );
        assert!(!Owner::Relation.says(&field, "role"));
        assert!(!Owner::Relation.says(&field, "sub"));
        assert!(Owner::Relation.says(&field, "specialises"));
    }

    #[test]
    fn a_tuple_struct_or_an_enum_is_refused_by_the_derives_name() {
        let tuple: DeriveInput = parse_quote!(
            struct Employment(i64);
        );
        let refused = Owner::Relation
            .named_fields(&tuple)
            .expect_err("refused")
            .to_string();
        assert_eq!(
            refused,
            "Relation can only be derived for a struct with named fields"
        );
        let choice: DeriveInput = parse_quote!(
            enum Kind {
                One,
            }
        );
        assert!(Owner::Entity.named_fields(&choice).is_err());
    }

    #[test]
    fn a_generic_struct_is_refused_as_no_fixed_type() {
        let input: DeriveInput = parse_quote!(
            struct Employment<T> {
                since: T,
            }
        );
        let refused = Owner::Relation
            .named_fields(&input)
            .expect_err("refused")
            .to_string();
        assert_eq!(
            refused,
            "Relation cannot be derived for a generic type; a relation type is one fixed type"
        );
        let entity = Owner::Entity
            .named_fields(&input)
            .expect_err("refused")
            .to_string();
        assert_eq!(
            entity,
            "Entity cannot be derived for a generic type; an entity type is one fixed type"
        );
    }
}
