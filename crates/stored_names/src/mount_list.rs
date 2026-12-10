//! The list a mount macro takes: markers, and the stored names retired on purpose.

use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Error, Ident, LitStr, Path, Token, bracketed};

/// What `mount_jobs!`, `mount_slices!` and `mount_projections!` take:
/// `Marker, other::Marker, retired = ["old_name", …]`, the key anywhere in the list and at most
/// once.
#[derive(Debug)]
pub struct MountList {
    /// The paths of the markers to mount, in order.
    pub markers: Vec<Path>,
    /// The stored names retired on purpose.
    pub retired: Vec<LitStr>,
}

impl Parse for MountList {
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
        return Err(Error::new_spanned(
            key,
            "a mount list takes markers and `retired = [\"name\", …]`",
        ));
    }
    if given {
        return Err(Error::new_spanned(key, "`retired` is given twice"));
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
    use syn::parse_str;

    use super::*;

    fn list(text: &str) -> MountList {
        parse_str(text).expect("a mount list")
    }

    fn refusal(text: &str) -> String {
        parse_str::<MountList>(text)
            .expect_err("no mount list")
            .to_string()
    }

    fn retired(list: &MountList) -> Vec<String> {
        list.retired.iter().map(LitStr::value).collect()
    }

    #[test]
    fn a_list_of_markers_retires_nothing() {
        let mounts = list("domain::jobs::LapseHold, SendReminder,");
        assert_eq!(mounts.markers.len(), 2);
        assert!(mounts.retired.is_empty());
    }

    #[test]
    fn an_empty_list_mounts_and_retires_nothing() {
        let mounts = list("");
        assert!(mounts.markers.is_empty());
        assert!(mounts.retired.is_empty());
    }

    #[test]
    fn retired_names_follow_the_markers() {
        let mounts = list("LapseHold, retired = [\"send_reminder\", \"invoice.reminder\"]");
        assert_eq!(mounts.markers.len(), 1);
        assert_eq!(retired(&mounts), ["send_reminder", "invoice.reminder"]);
    }

    #[test]
    fn retired_names_may_come_before_the_markers() {
        let mounts = list("retired = [\"send_reminder\"], LapseHold");
        assert_eq!(
            (mounts.markers.len(), retired(&mounts)),
            (1, vec!["send_reminder".to_owned()])
        );
    }

    #[test]
    fn retired_names_may_stand_alone() {
        let alone = list("retired = [\"send_reminder\",]");
        assert_eq!(
            (alone.markers.len(), retired(&alone)),
            (0, vec!["send_reminder".to_owned()])
        );
    }

    #[test]
    fn a_marker_named_retired_is_still_a_marker() {
        let mounts = list("retired, Other");
        assert_eq!(mounts.markers.len(), 2);
        assert!(mounts.retired.is_empty());
    }

    #[test]
    fn another_key_is_refused() {
        let other = refusal("LapseHold, gone = [\"a\"]");
        assert!(other.contains("retired = ["), "{other}");
    }

    #[test]
    fn a_second_retired_is_refused() {
        let twice = refusal("retired = [\"a\"], retired = [\"b\"]");
        assert!(twice.contains("given twice"), "{twice}");
    }
}
