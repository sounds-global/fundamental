//! An encrypted field of a `#[derive(Entity)]` or `#[derive(Relation)]` struct: one whose type
//! is a secret, stored as ciphertext, and one that is being encrypted or decrypted where it is
//! stored.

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

/// What `sealing` or `unsealing` says on a field: it is being converted where it is stored.
pub(super) struct InTransition {
    /// Where it is written.
    pub(super) span: Span,
    /// `true` for `sealing`, `false` for `unsealing`.
    pub(super) sealing: bool,
}

/// What a field has beside its type that an encrypted one cannot.
pub(super) struct Beside {
    pub(super) id: bool,
    pub(super) unique: bool,
    pub(super) constrained: bool,
}

/// What is stored under a field whose values are, or may be, ciphertext.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stored {
    /// Ciphertext only: an encrypted field.
    Envelopes,
    /// Plain text and ciphertext, and what is written is ciphertext: `sealing`.
    Sealing,
    /// Plain text and ciphertext, and what is written is plain text: `unsealing`.
    Unsealing,
}

/// How a field whose values are bound to its labels is sealed: one whose type is a secret, or
/// a plain one that is being decrypted in place.
pub(super) struct Sealed {
    key_id: String,
    stored: Stored,
}

impl Sealed {
    /// The sealing of `field`, of the `shape` its type has, when that type is a secret: under
    /// the key `encrypted` names, or the default one. With `transition`, the field is being
    /// encrypted in place (`sealing`, on a secret) or decrypted in place (`unsealing`, on a
    /// `String`).
    ///
    /// `encrypted` on a field of another type is refused, and so is what TypeDB would check
    /// against the ciphertext: a set, an id, `unique` and a value constraint.
    pub(super) fn of(
        field: &Field,
        shape: &FieldShape<'_>,
        encrypted: Option<&Encrypted>,
        transition: Option<&InTransition>,
        beside: &Beside,
    ) -> syn::Result<Option<Self>> {
        if let Some(unsealing) = transition.filter(|transition| !transition.sealing) {
            return Self::unsealing(field, shape, encrypted, unsealing, beside).map(Some);
        }
        if !is_secret(shape.value()) {
            if let Some(sealing) = transition {
                return Err(syn::Error::new(
                    sealing.span,
                    "`sealing` is for a field that was a `String` and is becoming encrypted: \
                     give the field the type `SecretString`, or remove `sealing`",
                ));
            }
            return encrypted.map_or(Ok(None), |encrypted| {
                Err(syn::Error::new(
                    encrypted.span,
                    "`encrypted` is for a field of a secret type, which is stored as \
                     ciphertext: give the field the type `SecretString` or `SecretBytes`, or \
                     remove `encrypted`",
                ))
            });
        }
        refuse_beside(field, shape, beside, "an encrypted field")?;
        if let Some(sealing) = transition.filter(|_| !is_named(shape.value(), "SecretString")) {
            return Err(syn::Error::new(
                sealing.span,
                "`sealing` is for a field that was a `String`, whose stored values are text: \
                 give the field the type `SecretString`, or remove `sealing`",
            ));
        }
        let key_id = encrypted
            .and_then(|encrypted| encrypted.key_id.as_ref())
            .map_or_else(|| DEFAULT_KEY.to_owned(), LitStr::value);
        let stored = if transition.is_some() {
            Stored::Sealing
        } else {
            Stored::Envelopes
        };
        Ok(Some(Self { key_id, stored }))
    }

    /// The sealing of `field` while it is decrypted in place: a `String`, bare or in an
    /// `Option`, whose stored envelopes open under whichever held key each one names.
    fn unsealing(
        field: &Field,
        shape: &FieldShape<'_>,
        encrypted: Option<&Encrypted>,
        unsealing: &InTransition,
        beside: &Beside,
    ) -> syn::Result<Self> {
        if let Some(encrypted) = encrypted {
            return Err(syn::Error::new(
                encrypted.span,
                "`unsealing` is for a field that is no longer encrypted, and `encrypted` says \
                 it is: remove one. An envelope still stored opens under the key it names",
            ));
        }
        if !is_named(shape.value(), "String") {
            return Err(syn::Error::new(
                unsealing.span,
                "`unsealing` is for a field that was a `SecretString` and is becoming plain: \
                 give the field the type `String`, or remove `unsealing`",
            ));
        }
        refuse_beside(field, shape, beside, "a field being decrypted in place")?;
        Ok(Self {
            key_id: DEFAULT_KEY.to_owned(),
            stored: Stored::Unsealing,
        })
    }

    /// Whether the field's value is written as it is, as a plain field's: one that is being
    /// decrypted in place.
    pub(super) fn writes_plain(&self) -> bool {
        self.stored == Stored::Unsealing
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

    /// The `string` attribute type the field is stored under, labelled `label`, with the
    /// marker that says what its values are.
    pub(super) fn attribute_type(&self, core: &TokenStream, label: &str) -> TokenStream {
        let marker = match self.stored {
            Stored::Envelopes => quote!(MARKER),
            Stored::Sealing => quote!(SEALING),
            Stored::Unsealing => quote!(UNSEALING),
        };
        quote! {
            #core::model::typeql::AttributeType {
                label: #label,
                sub: ::core::option::Option::None,
                is_abstract: false,
                value: #core::model::typeql::ValueType::String,
                constraints: &[#core::model::typeql::SealedField::#marker],
                independent: false,
            }
        }
    }

    /// The code that hands the field, with no instance, to `each_sealed_field`'s `visit`:
    /// none for a field in transition, which a reseal leaves alone.
    pub(super) fn declared(
        &self,
        core: &TokenStream,
        owner: Owner,
        index: usize,
    ) -> Option<TokenStream> {
        let sealed = self.field(core, owner, index);
        (self.stored == Stored::Envelopes).then(|| quote!(visit(&#sealed);))
    }

    /// The code that hands the field, with no instance, to `each_field_in_transition`'s
    /// `visit`, when it is in transition.
    pub(super) fn in_transition(
        &self,
        core: &TokenStream,
        owner: Owner,
        index: usize,
    ) -> Option<TokenStream> {
        let way = match self.stored {
            Stored::Envelopes => return None,
            Stored::Sealing => quote!(Sealing),
            Stored::Unsealing => quote!(Unsealing),
        };
        let sealed = self.field(core, owner, index);
        Some(quote!(visit(&#sealed, #core::model::typeql::Transition::#way);))
    }

    /// The code that hands `ident`'s plaintext to `each_sealed`'s `visit`: none for a field
    /// being decrypted in place, whose value is written as it is.
    pub(super) fn visit(
        &self,
        core: &TokenStream,
        owner: Owner,
        index: usize,
        (ident, shape): (&Ident, &FieldShape<'_>),
    ) -> Option<TokenStream> {
        if self.writes_plain() {
            return None;
        }
        let sealed = self.field(core, owner, index);
        // Named through the field's type, so a secret TypeDB cannot store is refused there.
        let value = shape.value();
        let plaintext = quote!(<#value as #core::model::typeql::Sealable>::to_plaintext);
        Some(if matches!(shape, FieldShape::Optional(_)) {
            quote! {
                if let ::core::option::Option::Some(value) = &self.#ident {
                    visit(&#sealed, &#plaintext(value));
                }
            }
        } else {
            quote!(visit(&#sealed, &#plaintext(&self.#ident));)
        })
    }

    /// The field initialiser that takes `ident` out of `owned`: its ciphertext opened, and,
    /// for a field in transition, plain text taken as it is.
    pub(super) fn taken(
        &self,
        core: &TokenStream,
        owner: Owner,
        index: usize,
        (ident, shape): (&Ident, &FieldShape<'_>),
    ) -> TokenStream {
        let sealed = self.field(core, owner, index);
        let value = shape.value();
        let optional = matches!(shape, FieldShape::Optional(_));
        let method = match (self.stored, optional) {
            (Stored::Envelopes, false) => quote!(sealed_one),
            (Stored::Envelopes, true) => quote!(sealed_optional),
            (Stored::Sealing, false) => quote!(sealing_one),
            (Stored::Sealing, true) => quote!(sealing_optional),
            (Stored::Unsealing, false) => quote!(unsealing_one),
            (Stored::Unsealing, true) => quote!(unsealing_optional),
        };
        quote!(#ident: owned.#method::<#value>(&#sealed)?)
    }
}

/// Refuses, for `field` named as `what`, what TypeDB would check against a ciphertext: a set,
/// an id, `unique` and a value constraint.
fn refuse_beside(
    field: &Field,
    shape: &FieldShape<'_>,
    beside: &Beside,
    what: &str,
) -> syn::Result<()> {
    if matches!(shape, FieldShape::Set(_)) {
        return Err(syn::Error::new_spanned(
            &field.ty,
            format!(
                "{what} holds one secret, or none in an `Option`: a set of them would be \
                 stored as ciphertexts TypeDB cannot tell apart"
            ),
        ));
    }
    let refused = if beside.id {
        "cannot be the id: its ciphertext is new each time it is written, so it identifies \
         nothing, and it is bound to the id"
    } else if beside.unique {
        "cannot be `unique`: TypeDB would compare ciphertexts, which differ for equal secrets"
    } else if beside.constrained {
        "takes no `regex`, `values` or `range`: TypeDB would check the ciphertext against it"
    } else {
        return Ok(());
    };
    Err(syn::Error::new_spanned(
        &field.ident,
        format!("{what} {refused}"),
    ))
}

/// Whether `ty` is written as one of the framework's secret types, by its last segment.
fn is_secret(ty: &Type) -> bool {
    SECRETS.iter().any(|secret| is_named(ty, secret))
}

/// Whether `ty` is written with `name` as its last segment.
///
/// A type a `macro_rules!` fragment handed over comes in a group with no delimiters: it is the
/// type inside.
fn is_named(ty: &Type, name: &str) -> bool {
    match ty {
        Type::Group(group) => is_named(&group.elem, name),
        Type::Path(path) => path
            .path
            .segments
            .last()
            .is_some_and(|last| last.ident == name),
        _ => false,
    }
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
        match Sealed::of(field, &shape, encrypted, None, beside) {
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

    /// What `field` is stored as when it is marked `sealing` (`true`) or `unsealing`.
    fn in_transition(
        field: &Field,
        sealing: bool,
        encrypted: Option<&Encrypted>,
        beside: &Beside,
    ) -> Result<Stored, String> {
        let shape = FieldShape::of(&field.ty).map_err(|refused| refused.to_string())?;
        let transition = InTransition {
            span: Span::call_site(),
            sealing,
        };
        match Sealed::of(field, &shape, encrypted, Some(&transition), beside) {
            Ok(Some(sealed)) => Ok(sealed.stored),
            Ok(None) => Err("not sealed".to_owned()),
            Err(refused) => Err(refused.to_string()),
        }
    }

    #[test]
    fn a_secret_string_marked_sealing_reads_both_and_writes_ciphertext() {
        let ssn: Field = parse_quote!(ssn: SecretString);
        assert_eq!(in_transition(&ssn, true, None, &PLAIN), Ok(Stored::Sealing));
        let optional: Field = parse_quote!(ssn: Option<SecretString>);
        let named = encrypted(Some("pii"));
        assert_eq!(
            in_transition(&optional, true, Some(&named), &PLAIN),
            Ok(Stored::Sealing)
        );
    }

    #[test]
    fn sealing_is_for_a_secret_string_only() {
        let name: Field = parse_quote!(name: String);
        let refused = in_transition(&name, true, None, &PLAIN).expect_err("refused");
        assert!(refused.contains("is becoming encrypted"), "{refused}");
        let bytes: Field = parse_quote!(token: SecretBytes);
        let refused = in_transition(&bytes, true, None, &PLAIN).expect_err("refused");
        assert!(
            refused.contains("whose stored values are text"),
            "{refused}"
        );
    }

    #[test]
    fn a_string_marked_unsealing_reads_both_and_writes_plain_text() {
        let ssn: Field = parse_quote!(ssn: String);
        assert_eq!(
            in_transition(&ssn, false, None, &PLAIN),
            Ok(Stored::Unsealing)
        );
        let optional: Field = parse_quote!(ssn: Option<String>);
        assert_eq!(
            in_transition(&optional, false, None, &PLAIN),
            Ok(Stored::Unsealing)
        );
    }

    #[test]
    fn unsealing_is_for_a_plain_string_that_names_no_key() {
        let secret: Field = parse_quote!(ssn: SecretString);
        let refused = in_transition(&secret, false, None, &PLAIN).expect_err("refused");
        assert!(refused.contains("is becoming plain"), "{refused}");
        let age: Field = parse_quote!(age: u8);
        let refused = in_transition(&age, false, None, &PLAIN).expect_err("refused");
        assert!(
            refused.contains("give the field the type `String`"),
            "{refused}"
        );
        let ssn: Field = parse_quote!(ssn: String);
        let keyed = encrypted(Some("pii"));
        let refused = in_transition(&ssn, false, Some(&keyed), &PLAIN).expect_err("refused");
        assert!(refused.contains("remove one"), "{refused}");
    }

    #[test]
    fn a_field_in_transition_takes_what_an_encrypted_one_takes_and_no_more() {
        let ssn: Field = parse_quote!(ssn: String);
        let unique = Beside {
            unique: true,
            ..PLAIN
        };
        let refused = in_transition(&ssn, false, None, &unique).expect_err("refused");
        assert!(
            refused.starts_with("a field being decrypted in place cannot be `unique`"),
            "{refused}"
        );
        let set: Field = parse_quote!(ssns: BTreeSet<String>);
        let refused = in_transition(&set, false, None, &PLAIN).expect_err("refused");
        assert!(refused.contains("holds one secret"), "{refused}");
        let secret: Field = parse_quote!(ssn: SecretString);
        let id = Beside { id: true, ..PLAIN };
        let refused = in_transition(&secret, true, None, &id).expect_err("refused");
        assert!(refused.contains("cannot be the id"), "{refused}");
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
