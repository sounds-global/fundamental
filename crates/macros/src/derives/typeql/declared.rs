//! What the struct attribute of a `#[derive(Entity)]` or `#[derive(Relation)]` says beside its
//! type: which connection the model is stored through, and what was renamed or retired.

use proc_macro2::TokenStream;
use quote::quote;
use syn::meta::ParseNestedMeta;
use syn::punctuated::Punctuated;
use syn::{LitStr, Path, Token, bracketed};

use super::label::checked_label;
use super::owner::Owner;

/// `domain = "…"` or `connection = Type`, `was = "…"` and `retired(owns = […], roles = […])`.
#[derive(Default)]
pub(super) struct Declared {
    domain: Option<LitStr>,
    connection: Option<Path>,
    was: Option<LitStr>,
    retired_owns: Vec<LitStr>,
    retired_roles: Vec<LitStr>,
}

impl Declared {
    /// Reads `meta` when it is one of these, and says whether it was.
    pub(super) fn take(&mut self, meta: &ParseNestedMeta<'_>, owner: Owner) -> syn::Result<bool> {
        if meta.path.is_ident("domain") {
            self.domain = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("connection") {
            self.connection = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("was") {
            let was: LitStr = meta.value()?.parse()?;
            checked_label(&was.value(), was.span())?;
            self.was = Some(was);
        } else if meta.path.is_ident("retired") {
            meta.parse_nested_meta(|retired| self.retire(&retired, owner))?;
        } else {
            return Ok(false);
        }
        if self.domain.is_some()
            && let Some(connection) = &self.connection
        {
            return Err(syn::Error::new_spanned(
                connection,
                "`domain` and `connection` both name the connection the model is stored \
                 through: keep one",
            ));
        }
        Ok(true)
    }

    /// One list of `retired(...)`: the attribute types no longer owned, the roles no longer
    /// related.
    fn retire(&mut self, meta: &ParseNestedMeta<'_>, owner: Owner) -> syn::Result<()> {
        let list = if meta.path.is_ident("owns") {
            &mut self.retired_owns
        } else if meta.path.is_ident("roles") && matches!(owner, Owner::Relation) {
            &mut self.retired_roles
        } else {
            let valid = match owner {
                Owner::Entity => "owns = [\"attribute-label\", …]",
                Owner::Relation => "owns = [\"attribute-label\", …], roles = [\"role\", …]",
            };
            return Err(meta.error(format!(
                "`retired` on {} takes {valid}: the labels the type had and gave up on purpose",
                owner.noun()
            )));
        };
        let value = meta.value()?;
        let content;
        bracketed!(content in value);
        for label in Punctuated::<LitStr, Token![,]>::parse_terminated(&content)? {
            checked_label(&label.value(), label.span())?;
            list.push(label);
        }
        Ok(())
    }

    /// Refuses `was` on the type when `sealed`, a field of it, is encrypted: a ciphertext is
    /// bound to the label of its type, so none would open under the new one.
    pub(super) fn refuse_rename_beside(&self, sealed: Option<&syn::Ident>) -> syn::Result<()> {
        let (Some(was), Some(sealed)) = (&self.was, sealed) else {
            return Ok(());
        };
        Err(syn::Error::new(
            was.span(),
            format!(
                "a type with an encrypted field cannot be renamed with `was`: the ciphertext of \
                 `{sealed}` is bound to the type's label, so no stored value would decrypt under \
                 the new one. Keep the label with `name = \"{}\"`, or move the data to a new \
                 type and retire this one",
                was.value()
            ),
        ))
    }

    /// The model's `DOMAIN`, when it names one.
    pub(super) fn domain(&self, core: &TokenStream) -> Option<TokenStream> {
        let name = match (&self.domain, &self.connection) {
            (Some(domain), _) => quote!(#domain),
            (None, Some(connection)) => quote!(<#connection as #core::model::Connection>::NAME),
            (None, None) => return None,
        };
        Some(quote!(const DOMAIN: &'static str = #name;))
    }

    /// The model's `CHANGES`, of what the struct says, what each owned field's attribute type
    /// was (`attributes_were`, an `Option<&str>` each) and the roles that were renamed
    /// (`roles_were`, an `(old, new)` each).
    pub(super) fn changes(
        &self,
        core: &TokenStream,
        attributes_were: &[TokenStream],
        roles_were: &[TokenStream],
    ) -> TokenStream {
        let was = self.was.as_ref().map_or_else(
            || quote!(::core::option::Option::None),
            |was| quote!(::core::option::Option::Some(#was)),
        );
        let retired_owns = &self.retired_owns;
        let retired_roles = &self.retired_roles;
        quote! {
            const CHANGES: #core::model::typeql::TypeChanges = #core::model::typeql::TypeChanges {
                was: #was,
                attributes_were: &[#(#attributes_were),*],
                roles_were: &[#(#roles_were),*],
                retired_owns: &[#(#retired_owns),*],
                retired_roles: &[#(#retired_roles),*],
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use syn::{Attribute, parse_quote};

    fn read(attr: &Attribute, owner: Owner) -> syn::Result<Declared> {
        let mut declared = Declared::default();
        attr.parse_nested_meta(|meta| {
            if declared.take(&meta, owner)? {
                Ok(())
            } else {
                Err(meta.error("not one of these"))
            }
        })?;
        Ok(declared)
    }

    fn refusal(attr: &Attribute, owner: Owner) -> String {
        read(attr, owner).err().expect("refused").to_string()
    }

    #[test]
    fn a_domain_becomes_the_models_domain() {
        let declared =
            read(&parse_quote!(#[entity(domain = "graph")]), Owner::Entity).expect("read");
        let domain = declared
            .domain(&quote!(core))
            .expect("a domain")
            .to_string();
        assert!(domain.contains("\"graph\""), "{domain}");
    }

    #[test]
    fn a_connection_names_the_domain_by_its_type() {
        let attr = parse_quote!(#[relation(connection = Graph)]);
        let declared = read(&attr, Owner::Relation).expect("read");
        let domain = declared
            .domain(&quote!(core))
            .expect("a domain")
            .to_string();
        assert!(
            domain.contains("Graph as core :: model :: Connection"),
            "{domain}"
        );
    }

    #[test]
    fn a_model_that_names_neither_keeps_the_default_domain() {
        let declared = read(&parse_quote!(#[entity(was = "user")]), Owner::Entity).expect("read");
        assert!(declared.domain(&quote!(core)).is_none());
    }

    #[test]
    fn a_domain_beside_a_connection_is_refused() {
        let attr = parse_quote!(#[entity(domain = "graph", connection = Graph)]);
        assert!(refusal(&attr, Owner::Entity).contains("keep one"));
    }

    #[test]
    fn what_was_renamed_and_retired_is_declared_as_the_models_changes() {
        let attr = parse_quote! {
            #[relation(was = "job", retired(owns = ["job-grade"], roles = ["witness"]))]
        };
        let declared = read(&attr, Owner::Relation).expect("read");
        let changes = declared.changes(&quote!(core), &[], &[]).to_string();
        assert!(changes.contains("Some (\"job\")"), "{changes}");
        assert!(
            changes.contains("retired_owns : & [\"job-grade\"]"),
            "{changes}"
        );
        assert!(
            changes.contains("retired_roles : & [\"witness\"]"),
            "{changes}"
        );
    }

    #[test]
    fn a_type_with_an_encrypted_field_is_not_renamed() {
        let declared = read(&parse_quote!(#[entity(was = "user")]), Owner::Entity).expect("read");
        assert!(declared.refuse_rename_beside(None).is_ok());
        let ssn: syn::Ident = parse_quote!(ssn);
        let refused = declared
            .refuse_rename_beside(Some(&ssn))
            .expect_err("refused")
            .to_string();
        assert!(
            refused.contains("cannot be renamed with `was`"),
            "{refused}"
        );
        assert!(refused.contains("name = \"user\""), "{refused}");
        assert!(Declared::default().refuse_rename_beside(Some(&ssn)).is_ok());
    }

    #[test]
    fn an_entity_retires_no_role() {
        let attr = parse_quote!(#[entity(retired(roles = ["witness"]))]);
        let refused = refusal(&attr, Owner::Entity);
        assert!(
            refused.contains("`retired` on an entity takes owns"),
            "{refused}"
        );
    }

    #[test]
    fn an_old_label_that_is_no_label_is_refused() {
        let attr = parse_quote!(#[entity(was = "not a label")]);
        assert!(read(&attr, Owner::Entity).is_err());
    }
}
