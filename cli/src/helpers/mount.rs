//! [`Mount`]: a marker listed in a mount macro.

use syn::parse::ParseStream;
use syn::{Error, Ident, LitStr, Macro, Token, bracketed};

use super::StoredNameKind;

/// A marker listed in a mount macro.
#[derive(Debug)]
pub(crate) struct Mount {
    kind: StoredNameKind,
    /// The crate whose list it is in.
    krate: String,
    /// The whole path, as written.
    path: String,
    /// The marker's own name, the last segment of the path.
    marker: String,
    /// The first segment of a path of several: the crate it names, or `crate`, `self` or
    /// `super`.
    first: Option<String>,
}

impl Mount {
    /// The markers `list` holds, past its `retired = ["…"]`: `list` is an invocation, in the
    /// crate `krate`, of the mount macro of `kind`.
    ///
    /// # Errors
    /// As the macros do, it refuses another key, a second `retired`, and what is no list of
    /// marker paths.
    pub(super) fn of_list(
        list: &Macro,
        kind: StoredNameKind,
        krate: &str,
    ) -> syn::Result<Vec<Self>> {
        list.parse_body_with(|input: ParseStream| Self::listed(input, kind, krate))
    }

    /// The kind of declaration the list mounts.
    pub(crate) fn kind(&self) -> StoredNameKind {
        self.kind
    }

    /// The crate whose list it is in.
    pub(super) fn krate(&self) -> &str {
        &self.krate
    }

    /// The whole path, as written.
    pub(super) fn path(&self) -> &str {
        &self.path
    }

    /// The marker's own name, the last segment of the path.
    pub(super) fn marker(&self) -> &str {
        &self.marker
    }

    /// The first segment of a path of several: the crate it names, or `crate`, `self` or
    /// `super`.
    pub(super) fn first(&self) -> Option<&str> {
        self.first.as_deref()
    }

    /// The markers the list `input` holds.
    fn listed(input: ParseStream, kind: StoredNameKind, krate: &str) -> syn::Result<Vec<Self>> {
        let mut mounts = Vec::new();
        let mut retired = false;
        while !input.is_empty() {
            if input.peek(Ident) && input.peek2(Token![=]) {
                read_retired(input, retired)?;
                retired = true;
            } else {
                let path: syn::Path = input.parse()?;
                let mount = Self::of_path(&path, kind, krate)
                    .ok_or_else(|| input.error("a marker path names nothing"))?;
                mounts.push(mount);
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(mounts)
    }

    /// `path` as a listed marker; none for a path of no segment.
    fn of_path(path: &syn::Path, kind: StoredNameKind, krate: &str) -> Option<Self> {
        let segments: Vec<String> = path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        let marker = segments.last().cloned()?;
        let first = segments.first().filter(|_| segments.len() > 1).cloned();
        Some(Self {
            kind,
            krate: krate.to_owned(),
            path: segments.join("::"),
            marker,
            first,
        })
    }
}

/// Reads past the `retired = ["…"]` that `input` is at. Another key is refused, and so is
/// `retired` when the list has `already` given it.
fn read_retired(input: ParseStream, already: bool) -> syn::Result<()> {
    let key: Ident = input.parse()?;
    if key != "retired" {
        return Err(Error::new(
            key.span(),
            "a mount list takes markers and `retired = [\"name\", …]`",
        ));
    }
    if already {
        return Err(Error::new(key.span(), "`retired` is given twice"));
    }
    input.parse::<Token![=]>()?;
    let content;
    bracketed!(content in input);
    content.parse_terminated(|name| name.parse::<LitStr>(), Token![,])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use syn::parse::Parser;

    use super::*;

    fn listed(list: &str) -> syn::Result<Vec<Mount>> {
        (|input: ParseStream| Mount::listed(input, StoredNameKind::Job, "www")).parse_str(list)
    }

    fn paths_of(list: &str) -> Vec<String> {
        listed(list)
            .expect("a mount list")
            .into_iter()
            .map(|mount| mount.path)
            .collect()
    }

    fn refusal_of(list: &str) -> String {
        listed(list).expect_err("no mount list").to_string()
    }

    #[test]
    fn the_markers_of_a_list_are_its_paths() {
        assert_eq!(
            paths_of("domain::jobs::LapseHold, SendReminder,"),
            ["domain::jobs::LapseHold", "SendReminder"]
        );
    }

    #[test]
    fn the_retired_names_of_a_list_are_not_markers() {
        assert_eq!(
            paths_of("retired = [\"send_reminder\"], LapseHold"),
            ["LapseHold"]
        );
    }

    #[test]
    fn another_key_is_refused_as_the_macros_refuse_it() {
        let refusal = refusal_of("LapseHold, gone = [\"a\"]");
        assert!(refusal.contains("retired = ["), "{refusal}");
    }

    #[test]
    fn a_second_retired_is_refused_as_the_macros_refuse_it() {
        let refusal = refusal_of("retired = [\"a\"], retired = [\"b\"]");
        assert!(refusal.contains("given twice"), "{refusal}");
    }

    #[test]
    fn a_listed_marker_keeps_its_kind_and_the_crate_of_its_list() {
        let mounts = listed("domain::jobs::LapseHold").expect("a mount list");
        let [mount] = mounts.as_slice() else {
            panic!("one marker: {mounts:?}");
        };
        assert_eq!(
            (mount.kind(), mount.krate(), mount.marker(), mount.first()),
            (StoredNameKind::Job, "www", "LapseHold", Some("domain"))
        );
    }
}
