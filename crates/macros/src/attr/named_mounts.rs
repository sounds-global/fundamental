//! What `mount_jobs!`, `mount_slices!` and `mount_projections!` take: the markers to mount, and
//! the stored names retired on purpose.

use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Ident, LitStr, Path, Token, bracketed};

/// `Marker, other::Marker, retired = ["old_name", …]`, the key anywhere in the list and at
/// most once.
pub(crate) struct NamedMounts {
    pub(crate) markers: Vec<Path>,
    pub(crate) retired: Vec<LitStr>,
}

impl Parse for NamedMounts {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut markers = Vec::new();
        let mut retired: Option<Vec<LitStr>> = None;
        while !input.is_empty() {
            if input.peek(Ident) && input.peek2(Token![=]) {
                retired = Some(retired_names(input, retired.is_some())?);
            } else {
                markers.push(input.parse::<Path>()?);
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(Self {
            markers,
            retired: retired.unwrap_or_default(),
        })
    }
}

/// The names of `retired = ["name", …]`, refusing another key and a second `retired`.
fn retired_names(input: ParseStream, given: bool) -> syn::Result<Vec<LitStr>> {
    let key: Ident = input.parse()?;
    if key != "retired" {
        return Err(syn::Error::new_spanned(
            key,
            "a mount list takes markers and `retired = [\"name\", …]`",
        ));
    }
    if given {
        return Err(syn::Error::new_spanned(key, "`retired` is given twice"));
    }
    input.parse::<Token![=]>()?;
    let content;
    bracketed!(content in input);
    let names: Punctuated<LitStr, Token![,]> =
        content.parse_terminated(|name| name.parse::<LitStr>(), Token![,])?;
    Ok(names.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use quote::quote;
    use syn::parse_quote;

    use super::*;

    fn retired(mounts: &NamedMounts) -> Vec<String> {
        mounts.retired.iter().map(LitStr::value).collect()
    }

    #[test]
    fn a_list_of_markers_retires_nothing() {
        let mounts: NamedMounts = parse_quote!(domain::jobs::LapseHold, SendReminder,);
        assert_eq!(mounts.markers.len(), 2);
        assert!(mounts.retired.is_empty());
    }

    #[test]
    fn an_empty_list_mounts_and_retires_nothing() {
        let mounts: NamedMounts = parse_quote!();
        assert!(mounts.markers.is_empty());
        assert!(mounts.retired.is_empty());
    }

    #[test]
    fn retired_names_follow_the_markers() {
        let mounts: NamedMounts =
            parse_quote!(LapseHold, retired = ["send_reminder", "invoice.reminder"]);
        assert_eq!(mounts.markers.len(), 1);
        assert_eq!(retired(&mounts), ["send_reminder", "invoice.reminder"]);
    }

    #[test]
    fn retired_names_may_come_first_or_alone() {
        let mounts: NamedMounts = parse_quote!(retired = ["send_reminder"], LapseHold);
        assert_eq!(mounts.markers.len(), 1);
        assert_eq!(retired(&mounts), ["send_reminder"]);
        let alone: NamedMounts = parse_quote!(retired = ["send_reminder",]);
        assert!(alone.markers.is_empty());
        assert_eq!(retired(&alone), ["send_reminder"]);
    }

    #[test]
    fn a_marker_named_retired_is_still_a_marker() {
        let mounts: NamedMounts = parse_quote!(retired, Other);
        assert_eq!(mounts.markers.len(), 2);
        assert!(mounts.retired.is_empty());
    }

    #[test]
    fn another_key_or_a_second_retired_is_refused() {
        let other = syn::parse2::<NamedMounts>(quote!(LapseHold, gone = ["a"]))
            .err()
            .expect("`gone` is no key")
            .to_string();
        assert!(other.contains("retired = ["), "{other}");
        let twice = syn::parse2::<NamedMounts>(quote!(retired = ["a"], retired = ["b"]))
            .err()
            .expect("`retired` twice")
            .to_string();
        assert!(twice.contains("given twice"), "{twice}");
    }
}
