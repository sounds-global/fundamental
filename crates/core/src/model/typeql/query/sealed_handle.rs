//! What [`EncryptedField`](super::EncryptedField) and
//! [`OptionalEncryptedField`](super::OptionalEncryptedField) share: a constructor, and every
//! method a query reads a value with, refused.

/// The methods of a handle on an encrypted attribute: `new`, and the comparisons, searches and
/// sort keys of a plain field, each bound by [`Plaintext`](super::Plaintext), which nothing
/// implements. Calling one does not compile, and the compiler says why.
macro_rules! sealed_handle {
    ($field:ident) => {
        impl<T> $field<T> {
            /// The handle on the encrypted `attribute` that `owner` owns.
            #[must_use]
            pub const fn new(owner: Var, attribute: &'static str) -> Self {
                Self {
                    owner,
                    attribute,
                    holds: PhantomData,
                }
            }

            /// The instance that owns the attribute.
            #[must_use]
            pub const fn owner(&self) -> &Var {
                &self.owner
            }

            /// The label of the attribute type the ciphertext is stored under.
            #[must_use]
            pub const fn attribute(&self) -> &'static str {
                self.attribute
            }
        }

        sealed_handle! {
            @comparing $field; eq, ne, gt, gte, lt, lte, one_of, contains, starts_with, like
        }

        sealed_handle! {
            @sorting $field; asc, desc
        }
    };
    (@comparing $field:ident; $($method:ident),+) => {
        impl<T> $field<T> {
            $(
                /// Refused: an encrypted field's value cannot be read by a query.
                pub fn $method<V>(&self, _value: V) -> Predicate
                where
                    Self: Plaintext,
                {
                    Plaintext::never(self)
                }
            )+
        }
    };
    (@sorting $field:ident; $($method:ident),+) => {
        impl<T> $field<T> {
            $(
                /// Refused: an encrypted field's value cannot be ordered by a query.
                pub fn $method(&self) -> SortKey
                where
                    Self: Plaintext,
                {
                    Plaintext::never(self)
                }
            )+
        }
    };
}
pub(super) use sealed_handle;
