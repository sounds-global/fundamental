//! [`Mount`]: a marker listed in a mount macro.

use fundamental_stored_names::MountList;
use syn::parse::ParseStream;
use syn::{Error, Macro};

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
        let list: MountList = input.parse()?;
        list.markers
            .iter()
            .map(|path| {
                Self::of_path(path, kind, krate)
                    .ok_or_else(|| Error::new_spanned(path, "a marker path names nothing"))
            })
            .collect()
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
    fn a_list_the_macros_refuse_is_refused_with_their_message() {
        let refusal = listed("LapseHold, gone = [\"a\"]").expect_err("`gone` is no key");
        assert!(refusal.to_string().contains("retired = ["), "{refusal}");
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
