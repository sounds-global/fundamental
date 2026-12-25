//! An encrypted field of a `#[derive(Entity)]` or `#[derive(Relation)]` struct: one whose type
//! is a secret, stored as ciphertext.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::spanned::Spanned as _;
use syn::{Field, Ident, LitStr, Type};

use super::field_shape::FieldShape;
use super::owner::Owner;

/// The names a secret type is written with, as the SQL derive reads them.
const SECRETS: [&str; 5] = [
    "Secret",
    "SecretString",
    "SecretBytes",
    "SecretJson",
    "DatabaseUrl",
];

/// The key id of a field that names none.
const DEFAULT_KEY: &str = "default";

/// What `encrypted` or `encrypted = "key"` says on a field.
pub(super) struct Encrypted {
    /// Where it is written.
    pub(super) span: Span,
    /// The key id it names.
    pub(super) key_id: Option<LitStr>,
}

impl Encrypted {
    /// Reads `encrypted`, alone or with the id of its key.
    pub(super) fn parse(meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<Self> {
        let key_id = if meta.input.peek(syn::Token![=]) {
            Some(meta.value()?.parse()?)
        } else {
            None
        };
        Ok(Self {
            span: meta.path.span(),
            key_id,
        })
    }
}

/// What a field has beside its type that an encrypted one cannot.
pub(super) struct Beside {
    pub(super) id: bool,
    pub(super) unique: bool,
    pub(super) constrained: bool,
}

/// How a field whose type is a secret is sealed.
pub(super) struct Sealed {
    key_id: String,
}

impl Sealed {
    /// The sealing of `field`, of the `shape` its type has, when that type is a secret: under
    /// the key `encrypted` names, or the default one.
    ///
    /// `encrypted` on a field of another type is refused, and so is what TypeDB would check
    /// against the ciphertext: a set, an id, `unique` and a value constraint.
    pub(super) fn of(
        field: &Field,
        shape: &FieldShape<'_>,
        encrypted: Option<&Encrypted>,
        beside: &Beside,
    ) -> syn::Result<Option<Self>> {
        if !is_secret(shape.value()) {
            return encrypted.map_or(Ok(None), |encrypted| {
                Err(syn::Error::new(
                    encrypted.span,
                    "`encrypted` is for a field of a secret type, which is stored as \
                     ciphertext: give the field the type `SecretString` or `SecretBytes`, or \
                     remove `encrypted`",
                ))
            });
        }
        if matches!(shape, FieldShape::Set(_)) {
            return Err(syn::Error::new_spanned(
                &field.ty,
                "an encrypted field holds one secret, or none in an `Option`: a set of them \
                 would be stored as ciphertexts TypeDB cannot tell apart",
            ));
        }
        let refused = if beside.id {
            Some(
                "an encrypted field cannot be the id: its ciphertext is new each time it is \
                 written, so it identifies nothing, and it is bound to the id",
            )
        } else if beside.unique {
            Some(
                "an encrypted field cannot be `unique`: TypeDB would compare ciphertexts, \
                 which differ for equal secrets",
            )
        } else if beside.constrained {
            Some(
                "an encrypted field takes no `regex`, `values` or `range`: TypeDB would check \
                 the ciphertext against it",
            )
        } else {
            None
        };
        if let Some(refused) = refused {
            return Err(syn::Error::new_spanned(&field.ident, refused));
        }
        let key_id = encrypted
            .and_then(|encrypted| encrypted.key_id.as_ref())
            .map_or_else(|| DEFAULT_KEY.to_owned(), LitStr::value);
        Ok(Some(Self { key_id }))
    }

    /// The `SealedField` of the `index`th field `owner`'s model declares.
    fn field(&self, core: &TokenStream, owner: Owner, index: usize) -> TokenStream {
        let model = owner.model_trait(core);
        let key = match owner {
            Owner::Entity => quote!(<Self as #model>::TYPE.key_in(<Self as #model>::ANCESTORS)),
            Owner::Relation => quote!(<Self as #model>::KEY),
        };
        let key_id = &self.key_id;
        quote! {
            #core::model::typeql::SealedField {
                owner: <Self as #model>::TYPE.label,
                attribute: <Self as #model>::TYPE.owns[#index].attribute,
                key: #key,
                key_id: #key_id,
            }
        }
    }

    /// The `string` attribute type the ciphertext is stored under, labelled `label`.
    pub(super) fn attribute_type(core: &TokenStream, label: &str) -> TokenStream {
        quote! {
            #core::model::typeql::AttributeType {
                label: #label,
                sub: ::core::option::Option::None,
                is_abstract: false,
                value: #core::model::typeql::ValueType::String,
                constraints: &[#core::model::typeql::SealedField::MARKER],
                independent: false,
            }
        }
    }

    /// The code that hands the field, with no instance, to `each_sealed_field`'s `visit`.
    pub(super) fn declared(&self, core: &TokenStream, owner: Owner, index: usize) -> TokenStream {
        let sealed = self.field(core, owner, index);
        quote!(visit(&#sealed);)
    }

    /// The code that hands `ident`'s plaintext to `each_sealed`'s `visit`.
    pub(super) fn visit(
        &self,
        core: &TokenStream,
        owner: Owner,
        index: usize,
        (ident, shape): (&Ident, &FieldShape<'_>),
    ) -> TokenStream {
        let sealed = self.field(core, owner, index);
        // Named through the field's type, so a secret TypeDB cannot store is refused there.
        let value = shape.value();
        let plaintext = quote!(<#value as #core::model::typeql::Sealable>::to_plaintext);
        if matches!(shape, FieldShape::Optional(_)) {
            quote! {
                if let ::core::option::Option::Some(value) = &self.#ident {
                    visit(&#sealed, &#plaintext(value));
                }
            }
        } else {
            quote!(visit(&#sealed, &#plaintext(&self.#ident));)
        }
    }

    /// The field initialiser that opens `ident`'s ciphertext out of `owned`.
    pub(super) fn taken(
        &self,
        core: &TokenStream,
        owner: Owner,
        index: usize,
        (ident, shape): (&Ident, &FieldShape<'_>),
    ) -> TokenStream {
        let sealed = self.field(core, owner, index);
        let value = shape.value();
        let method = if matches!(shape, FieldShape::Optional(_)) {
            quote!(sealed_optional)
        } else {
            quote!(sealed_one)
        };
        quote!(#ident: owned.#method::<#value>(&#sealed)?)
    }
}

/// Whether `ty` is written as one of the framework's secret types, by its last segment.
fn is_secret(ty: &Type) -> bool {
    let Type::Path(path) = ty else {
        return false;
    };
    path.path
        .segments
        .last()
        .is_some_and(|last| SECRETS.iter().any(|secret| last.ident == secret))
}

#[cfg(test)]
mod tests {
    use syn::parse_quote;

    use super::*;

    const PLAIN: Beside = Beside {
        id: false,
        unique: false,
        constrained: false,
    };

    fn sealed(
        field: &Field,
        encrypted: Option<&Encrypted>,
        beside: &Beside,
    ) -> Result<String, String> {
        let shape = FieldShape::of(&field.ty).map_err(|refused| refused.to_string())?;
        match Sealed::of(field, &shape, encrypted, beside) {
            Ok(Some(sealed)) => Ok(sealed.key_id),
            Ok(None) => Ok("plain".to_owned()),
            Err(refused) => Err(refused.to_string()),
        }
    }

    fn encrypted(key_id: Option<&str>) -> Encrypted {
        Encrypted {
            span: Span::call_site(),
            key_id: key_id.map(|key_id| LitStr::new(key_id, Span::call_site())),
        }
    }

    #[test]
    fn a_secret_type_is_sealed_under_the_default_key_or_the_one_it_names() {
        let ssn: Field = parse_quote!(ssn: SecretString);
        assert_eq!(sealed(&ssn, None, &PLAIN), Ok("default".to_owned()));
        let named = encrypted(Some("pii"));
        assert_eq!(sealed(&ssn, Some(&named), &PLAIN), Ok("pii".to_owned()));
        let optional: Field = parse_quote!(token: Option<fundamental::secrets::SecretBytes>);
        assert_eq!(sealed(&optional, None, &PLAIN), Ok("default".to_owned()));
    }

    #[test]
    fn a_plain_type_is_not_sealed_and_cannot_be_marked_encrypted() {
        let name: Field = parse_quote!(name: String);
        assert_eq!(sealed(&name, None, &PLAIN), Ok("plain".to_owned()));
        let refused = sealed(&name, Some(&encrypted(None)), &PLAIN).expect_err("refused");
        assert!(
            refused.contains("is for a field of a secret type"),
            "{refused}"
        );
    }

    #[test]
    fn a_set_of_secrets_is_refused() {
        let tokens: Field = parse_quote!(tokens: BTreeSet<SecretString>);
        let refused = sealed(&tokens, None, &PLAIN).expect_err("refused");
        assert!(refused.contains("holds one secret"), "{refused}");
    }

    #[test]
    fn what_typedb_would_check_against_the_ciphertext_is_refused() {
        let ssn: Field = parse_quote!(ssn: SecretString);
        let refusal = |beside: Beside| sealed(&ssn, None, &beside).expect_err("refused");
        let id = refusal(Beside { id: true, ..PLAIN });
        assert!(id.contains("cannot be the id"), "{id}");
        let unique = refusal(Beside {
            unique: true,
            ..PLAIN
        });
        assert!(unique.contains("cannot be `unique`"), "{unique}");
        let constrained = refusal(Beside {
            constrained: true,
            ..PLAIN
        });
        assert!(constrained.contains("takes no `regex`"), "{constrained}");
    }
}
