//! [`MountList`]: a mount list in an app's source that a generator adds a new item to.

use super::{MountInsert, is_rust_identifier};

/// A mount list an app declares in its source, as `fun new`, `fun add app` and `fun add authz`
/// write it: one `fundamental::<macro>! { … }` line (`assemble_schema! { … }` for the
/// namespaces) that names each item the app serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MountList {
    /// `mount_actions!` in the app crate's `src/lib.rs`: the actions an API or web app serves.
    Actions,
    /// `mount_slices!` in the app crate's `src/lib.rs`: the slices a sync server serves.
    Slices,
    /// `mount_device_slices!` in the native crate's `src/lib.rs`: the slices a native host syncs.
    DeviceSlices,
    /// `mount_projections!` in the app crate's `src/lib.rs`: the projections a sync server keeps
    /// fresh.
    Projections,
    /// `mount_messages!` in the app crate's `src/lib.rs`: the messages a worker subscribes to.
    Messages,
    /// `assemble_schema!` in the app crate's `src/authz.rs`, which `fun add authz` writes: the
    /// namespaces the app's authorization schema assembles.
    Namespaces,
}

impl MountList {
    /// The macro that declares the list.
    pub(crate) fn macro_name(self) -> &'static str {
        match self {
            Self::Actions => "mount_actions",
            Self::Slices => "mount_slices",
            Self::DeviceSlices => "mount_device_slices",
            Self::Projections => "mount_projections",
            Self::Messages => "mount_messages",
            Self::Namespaces => "assemble_schema",
        }
    }

    /// The macro as the list invokes it: by its path in `fundamental`, or by its bare name for
    /// the macro `src/authz.rs` defines itself.
    fn invocation(self) -> String {
        match self {
            Self::Namespaces => format!("{}!", self.macro_name()),
            _ => format!("fundamental::{}!", self.macro_name()),
        }
    }

    /// The file that holds the list, relative to the app's directory, with `/` separators.
    pub(crate) fn file(self) -> &'static str {
        match self {
            Self::Actions | Self::Slices | Self::Projections | Self::Messages => "src/lib.rs",
            Self::DeviceSlices => "native/src/lib.rs",
            Self::Namespaces => "src/authz.rs",
        }
    }

    /// Whether the file that holds the list is written by a later command, so an app may not have
    /// it yet: the `src/authz.rs` that `fun add authz` writes. Every other list's file is written
    /// with the app.
    pub(crate) fn file_written_later(self) -> bool {
        match self {
            Self::Namespaces => true,
            Self::Actions
            | Self::Slices
            | Self::DeviceSlices
            | Self::Projections
            | Self::Messages => false,
        }
    }

    /// The list naming `item` alone, as a developer pastes it.
    pub(crate) fn line(self, item: &str) -> String {
        format!("{} {{ {item} }}", self.invocation())
    }

    /// `source` with `item` added to the end of the list, or why it is not.
    ///
    /// Only a plain braced list is edited: one line, the only one in `source` that starts with
    /// the macro's invocation, holding nothing but the braces around paths separated by commas.
    /// Every other shape is left to the developer.
    pub(crate) fn insert(self, source: &str, item: &str) -> MountInsert {
        let (at, line, items) = match self.plain(source) {
            Ok(found) => found,
            Err(settled) => return settled,
        };
        if items.contains(&item) {
            return MountInsert::AlreadyListed;
        }
        let invocation = self.invocation();
        let indent = &line[..line.len() - line.trim_start().len()];
        let listed: Vec<&str> = items.into_iter().chain([item]).collect();
        let edited = format!("{indent}{invocation} {{ {} }}", listed.join(", "));
        let mut out: Vec<&str> = source.lines().collect();
        out[at] = &edited;
        let mut text = out.join("\n");
        if source.ends_with('\n') {
            text.push('\n');
        }
        MountInsert::Added(text)
    }

    /// The entries of the list in `source`, as written: `domain_shop::Greet`, `Greet`. Empty when
    /// `source` declares no such list or it is not a plain braced list.
    pub(crate) fn entries(self, source: &str) -> Vec<&str> {
        self.plain(source)
            .map(|(_, _, items)| items)
            .unwrap_or_default()
    }

    /// The list in `source` when it is a plain braced list: the index of its line, the line, and
    /// its entries; else what [`Self::insert`] makes of it, absent or not plain.
    fn plain(self, source: &str) -> Result<(usize, &str, Vec<&str>), MountInsert> {
        let invocation = self.invocation();
        let mut lines = source
            .lines()
            .enumerate()
            .filter(|(_, line)| line.trim_start().starts_with(&invocation));
        let Some((at, line)) = lines.next() else {
            return Err(MountInsert::Absent);
        };
        if lines.next().is_some() {
            return Err(MountInsert::Unplain {
                why: "the list is declared more than once",
            });
        }
        let rest = line.trim_start()[invocation.len()..].trim();
        plain_items(rest)
            .map(|items| (at, line, items))
            .map_err(|why| MountInsert::Unplain { why })
    }
}

/// The items of `rest`, what follows the macro's `!` on its line, when it is a plain braced
/// list; why it is not otherwise.
fn plain_items(rest: &str) -> Result<Vec<&str>, &'static str> {
    let inner = rest
        .strip_prefix('{')
        .ok_or("the list does not open with a brace on its line")?;
    let (body, after) = inner
        .split_once('}')
        .ok_or("the list does not close on the line it opens")?;
    if !after.trim().is_empty() {
        return Err("something follows the list's closing brace");
    }
    let items: Vec<&str> = body
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect();
    if items.iter().all(|item| is_path(item)) {
        Ok(items)
    } else {
        Err("the list holds something other than paths")
    }
}

/// Whether `item` is a Rust path such as `domain_shop::slices::Mine`.
fn is_path(item: &str) -> bool {
    item.split("::").all(is_rust_identifier)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: &str = "domain_shop::Greet";

    fn unplain(source: &str) -> &'static str {
        match MountList::Actions.insert(source, ITEM) {
            MountInsert::Unplain { why } => why,
            other => panic!("expected an unplain list: {other:?}"),
        }
    }

    #[test]
    fn an_item_is_added_after_those_listed_keeping_the_indent_and_the_rest() {
        let source = "// a\n  fundamental::mount_actions! { a::B, }\nfn x() {}\n";
        assert_eq!(
            MountList::Actions.insert(source, ITEM),
            MountInsert::Added(
                "// a\n  fundamental::mount_actions! { a::B, domain_shop::Greet }\nfn x() {}\n"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_gated_list_is_edited_under_its_gate() {
        let source = "#[cfg(feature = \"ssr\")]\nfundamental::mount_slices! {}\n";
        assert_eq!(
            MountList::Slices.insert(source, "s::Mine"),
            MountInsert::Added(
                "#[cfg(feature = \"ssr\")]\nfundamental::mount_slices! { s::Mine }\n".to_owned()
            )
        );
    }

    #[test]
    fn a_list_named_only_in_a_comment_is_absent() {
        let source = "// fundamental::mount_actions! {}\n";
        assert_eq!(MountList::Actions.insert(source, ITEM), MountInsert::Absent);
    }

    #[test]
    fn the_device_list_is_not_taken_for_the_server_list() {
        let source = "fundamental::mount_device_slices! {}\n";
        assert_eq!(MountList::Slices.insert(source, ITEM), MountInsert::Absent);
    }

    #[test]
    fn a_list_declared_twice_is_not_edited() {
        let source = "fundamental::mount_actions! {}\nfundamental::mount_actions! {}\n";
        assert_eq!(unplain(source), "the list is declared more than once");
    }

    #[test]
    fn a_list_followed_by_more_on_its_line_is_not_edited() {
        assert_eq!(
            unplain("fundamental::mount_actions! {} // served\n"),
            "something follows the list's closing brace"
        );
    }

    #[test]
    fn a_list_holding_more_than_paths_is_not_edited() {
        assert_eq!(
            unplain("fundamental::mount_actions! { #[cfg(x)] a::B }\n"),
            "the list holds something other than paths"
        );
    }

    #[test]
    fn a_list_in_parentheses_is_not_edited() {
        assert_eq!(
            unplain("fundamental::mount_actions!(a::B);\n"),
            "the list does not open with a brace on its line"
        );
    }

    #[test]
    fn the_projections_list_is_its_own_and_lies_in_the_app_crate() {
        let source = "fundamental::mount_slices! {}\nfundamental::mount_projections! {}\n";
        assert_eq!(
            MountList::Projections.insert(source, "p::Summary"),
            MountInsert::Added(
                "fundamental::mount_slices! {}\nfundamental::mount_projections! { p::Summary }\n"
                    .to_owned()
            )
        );
        assert_eq!(MountList::Projections.file(), "src/lib.rs");
    }

    #[test]
    fn a_namespace_is_added_to_the_schema_the_app_assembles_by_its_own_macro() {
        let source = "fn assembled() -> R {\n    assemble_schema! {}\n}\n";
        assert_eq!(
            MountList::Namespaces.insert(source, "d::authz::User"),
            MountInsert::Added(
                "fn assembled() -> R {\n    assemble_schema! { d::authz::User }\n}\n".to_owned()
            )
        );
        assert_eq!(MountList::Namespaces.file(), "src/authz.rs");
    }

    #[test]
    fn the_macro_that_assembles_the_schema_is_not_taken_for_its_list() {
        let source = "macro_rules! assemble_schema {\n    () => {};\n}\n";
        assert_eq!(
            MountList::Namespaces.insert(source, "d::authz::User"),
            MountInsert::Absent
        );
    }

    #[test]
    fn the_namespaces_line_names_the_macro_bare() {
        assert_eq!(
            MountList::Namespaces.line("d::authz::User"),
            "assemble_schema! { d::authz::User }"
        );
    }

    #[test]
    fn a_listed_item_is_reported_as_listed() {
        let source = "fundamental::mount_actions! { domain_shop::Greet }\n";
        assert_eq!(
            MountList::Actions.insert(source, ITEM),
            MountInsert::AlreadyListed
        );
    }

    #[test]
    fn the_entries_of_a_plain_list_are_read_as_written() {
        let source = "fundamental::mount_actions! { domain_shop::Greet, Mine }\n";
        assert_eq!(
            MountList::Actions.entries(source),
            ["domain_shop::Greet", "Mine"]
        );
    }

    #[test]
    fn an_absent_list_has_no_entries() {
        assert!(MountList::Actions.entries("fn x() {}\n").is_empty());
    }

    #[test]
    fn a_list_that_is_not_plain_has_no_entries() {
        assert!(
            MountList::Actions
                .entries("fundamental::mount_actions! {\n    a::B,\n}\n")
                .is_empty()
        );
    }

    #[test]
    fn only_the_namespaces_list_lies_in_a_file_written_later() {
        assert!(MountList::Namespaces.file_written_later());
        for list in [
            MountList::Actions,
            MountList::Slices,
            MountList::DeviceSlices,
            MountList::Projections,
            MountList::Messages,
        ] {
            assert!(!list.file_written_later(), "{list:?}");
        }
    }
}
