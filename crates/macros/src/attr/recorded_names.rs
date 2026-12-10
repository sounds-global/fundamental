//! The stored names an app recorded in its committed `names.lock`, and the check a mount macro
//! makes of its list against them.

use std::env::var;
use std::fs::read_to_string;
use std::path::Path;

use fundamental_stored_names::{StoredNameKind, names_lock};
use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use syn::{Error, LitStr};

use super::mount_lists::MountLists;

/// The names of one kind of declaration that an app's `names.lock` holds.
///
/// `fun dev` and `fun build` write the file, a line `<kind> <name>` for each name the app
/// mounts; a blank line or one starting with `#` says nothing.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RecordedNames {
    /// The kind of declaration the names were read for, and the mount list that is checked.
    kind: StoredNameKind,
    /// The file the names were read from, for the build to follow its changes.
    file: Option<String>,
    names: Vec<String>,
}

impl RecordedNames {
    /// What a crate with no `names.lock` has recorded of `kind`: nothing.
    pub(crate) fn empty(kind: StoredNameKind) -> Self {
        Self {
            kind,
            file: None,
            names: Vec::new(),
        }
    }

    /// The names of `kind` recorded by the crate being compiled; none when it has no
    /// `names.lock`.
    ///
    /// # Errors
    /// When the file cannot be read, holds a line that is not `<kind> <name>`, or the crate
    /// has several lists of `kind`'s mount macro to check it against.
    pub(crate) fn of_this_crate(kind: StoredNameKind) -> syn::Result<Self> {
        let Ok(dir) = var("CARGO_MANIFEST_DIR") else {
            return Ok(Self::empty(kind));
        };
        Self::of_crate(Path::new(&dir), kind)
    }

    /// The names of `kind` recorded by the crate at `dir`; none when it has no `names.lock`.
    fn of_crate(dir: &Path, kind: StoredNameKind) -> syn::Result<Self> {
        let path = dir.join(names_lock::FILE);
        if !path.exists() {
            return Ok(Self::empty(kind));
        }
        let refused = |problem: String| Error::new(Span::call_site(), problem);
        let within = |problem: String| refused(format!("{}: {problem}", path.display()));
        let text = read_to_string(&path).map_err(|error| within(error.to_string()))?;
        let names = names_lock::recorded(&text)
            .map_err(|line| within(line.to_string()))?
            .into_iter()
            .filter_map(|(of, name)| (of == kind).then_some(name))
            .collect();
        let lists = MountLists::under(&dir.join("src"), kind).map_err(refused)?;
        if let Some(refusal) = lists.refusal(kind) {
            return Err(refused(refusal));
        }
        Ok(Self {
            kind,
            file: Some(path.display().to_string()),
            names,
        })
    }

    /// The check of the kind's mount list: a constant that fails the build for each recorded
    /// name that is neither among `mounted`, the name of each listed marker, nor in `retired`,
    /// and for each retired name that is still mounted.
    pub(crate) fn check(&self, mounted: &[TokenStream2], retired: &[LitStr]) -> TokenStream2 {
        let kind = self.kind;
        let mount_macro = kind.mount_macro();
        let retired_names: Vec<String> = retired.iter().map(LitStr::value).collect();
        let vanished = self
            .names
            .iter()
            .filter(|name| !retired_names.contains(name))
            .map(|name| {
                let message = braces_escaped(&vanished_message(kind, name));
                quote! {
                    if !mounted(#name) {
                        ::core::panic!(#message);
                    }
                }
            });
        let kept = retired_names.iter().map(|name| {
            let message = braces_escaped(&format!(
                "the {kind} `{name}` is both mounted and retired in `{mount_macro}!`; \
                 keep one"
            ));
            quote! {
                if mounted(#name) {
                    ::core::panic!(#message);
                }
            }
        });
        let followed = self.file.as_ref().map(|file| {
            quote! { const _: &str = ::core::include_str!(#file); }
        });

        quote! {
            const _: () = {
                #followed
                const MOUNTED: &[&str] = &[ #(#mounted),* ];

                #[allow(dead_code, clippy::indexing_slicing, clippy::arithmetic_side_effects)]
                const fn mounted(name: &str) -> bool {
                    let name = name.as_bytes();
                    let mut at = 0;
                    while at < MOUNTED.len() {
                        let other = MOUNTED[at].as_bytes();
                        if other.len() == name.len() {
                            let mut byte = 0;
                            while byte < name.len() && other[byte] == name[byte] {
                                byte += 1;
                            }
                            if byte == name.len() {
                                return true;
                            }
                        }
                        at += 1;
                    }
                    false
                }

                #(#vanished)*
                #(#kept)*
            };
        }
    }
}

/// What the build says of a recorded name that is no longer mounted: the name and both fixes.
fn vanished_message(kind: StoredNameKind, name: &str) -> String {
    let mount_macro = kind.mount_macro();
    let file = names_lock::FILE;
    format!(
        "the {kind} `{name}` is recorded in {file} and `{mount_macro}!` no longer mounts \
         it, which strands what is stored under that name. If it was renamed, pin the old name \
         on the renamed function with `name = \"{name}\"`. If it is gone on purpose, list it as \
         retired: `{mount_macro}! {{ …, retired = [\"{name}\"] }}`"
    )
}

/// `message` as a format string that prints it as it is.
fn braces_escaped(message: &str) -> String {
    message.replace('{', "{{").replace('}', "}}")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn recorded(names: &[&str]) -> RecordedNames {
        RecordedNames {
            kind: StoredNameKind::Job,
            file: None,
            names: names.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    fn checked(recorded: &RecordedNames, retired: &[&str]) -> String {
        let retired: Vec<LitStr> = retired
            .iter()
            .map(|name| LitStr::new(name, Span::call_site()))
            .collect();
        recorded
            .check(&[quote!(<LapseHold as JobFunction>::NAME)], &retired)
            .to_string()
    }

    /// A crate directory whose `names.lock` is `names`, with each of `sources` under `src`.
    fn crate_with(names: &str, sources: &[(&str, &str)]) -> TempDir {
        let dir = TempDir::new().expect("tempdir");
        fs::write(dir.path().join(names_lock::FILE), names).expect("write");
        fs::create_dir_all(dir.path().join("src")).expect("src");
        for (file, text) in sources {
            fs::write(dir.path().join("src").join(file), text).expect("write");
        }
        dir
    }

    #[test]
    fn only_the_names_of_the_kind_asked_for_are_read() {
        let dir = crate_with("job lapse_hold\nslice mine\njob send_reminder\n", &[]);
        let read = RecordedNames::of_crate(dir.path(), StoredNameKind::Job).expect("readable");
        assert_eq!(read.names, ["lapse_hold", "send_reminder"]);
    }

    #[test]
    fn a_crate_without_the_file_has_recorded_nothing() {
        let dir = TempDir::new().expect("tempdir");
        let read =
            RecordedNames::of_crate(dir.path(), StoredNameKind::Job).expect("no file is no error");
        assert_eq!(read, RecordedNames::empty(StoredNameKind::Job));
    }

    #[test]
    fn the_build_follows_the_file_it_read() {
        let dir = crate_with("job lapse_hold\n", &[]);
        let read = RecordedNames::of_crate(dir.path(), StoredNameKind::Job).expect("readable");
        let check = checked(&read, &[]);
        let path = dir.path().join(names_lock::FILE).display().to_string();
        assert!(
            check.contains("include_str !") && check.contains(&path),
            "{check}"
        );
    }

    #[test]
    fn a_file_that_cannot_be_parsed_is_refused_naming_it_and_the_line() {
        let dir = crate_with("lapse_hold\n", &[]);
        let refusal = RecordedNames::of_crate(dir.path(), StoredNameKind::Job)
            .expect_err("a bare name is refused")
            .to_string();
        let path = dir.path().join(names_lock::FILE).display().to_string();
        assert!(refusal.contains(&path), "{refusal}");
        assert!(refusal.contains("line 1 is `lapse_hold`"), "{refusal}");
    }

    #[test]
    fn a_crate_with_the_file_and_one_list_of_the_kind_is_read() {
        let dir = crate_with(
            "slice mine\n",
            &[("lib.rs", "fundamental::mount_slices! { Mine }\n")],
        );
        let read = RecordedNames::of_crate(dir.path(), StoredNameKind::Slice).expect("one list");
        assert_eq!(read.names, ["mine"]);
    }

    #[test]
    fn a_crate_with_the_file_and_two_lists_of_the_kind_is_refused() {
        let dir = crate_with(
            "slice mine\nslice theirs\n",
            &[
                ("api.rs", "fundamental::mount_slices! { Mine }\n"),
                ("web.rs", "fundamental::mount_slices! { Theirs }\n"),
            ],
        );
        let refusal = RecordedNames::of_crate(dir.path(), StoredNameKind::Slice)
            .expect_err("each list would miss the other's names")
            .to_string();
        assert!(
            refusal.contains("2 `mount_slices!` lists (in api.rs, web.rs)"),
            "{refusal}"
        );
    }

    #[test]
    fn two_lists_of_another_kind_do_not_refuse_this_one() {
        let dir = crate_with(
            "job lapse_hold\n",
            &[
                ("api.rs", "fundamental::mount_slices! { Mine }\n"),
                ("web.rs", "fundamental::mount_slices! { Theirs }\n"),
                ("lib.rs", "fundamental::mount_jobs! { LapseHold }\n"),
            ],
        );
        let read = RecordedNames::of_crate(dir.path(), StoredNameKind::Job).expect("one list");
        assert_eq!(read.names, ["lapse_hold"]);
    }

    #[test]
    fn each_recorded_name_must_be_mounted() {
        let check = checked(&recorded(&["lapse_hold", "send_reminder"]), &[]);
        assert!(
            check.contains("if ! mounted (\"lapse_hold\")")
                && check.contains("if ! mounted (\"send_reminder\")"),
            "{check}"
        );
    }

    #[test]
    fn the_failure_of_a_vanished_name_names_it() {
        let message = vanished_message(StoredNameKind::Job, "send_reminder");
        assert!(
            message.contains("the job `send_reminder` is recorded in names.lock"),
            "{message}"
        );
    }

    #[test]
    fn the_failure_of_a_vanished_name_tells_to_pin_it() {
        let message = vanished_message(StoredNameKind::Job, "send_reminder");
        assert!(message.contains("`name = \"send_reminder\"`"), "{message}");
    }

    #[test]
    fn the_failure_of_a_vanished_name_tells_to_retire_it() {
        let message = vanished_message(StoredNameKind::Job, "send_reminder");
        assert!(
            message.contains("`mount_jobs! { …, retired = [\"send_reminder\"] }`"),
            "{message}"
        );
    }

    #[test]
    fn the_failure_is_printed_as_written() {
        assert_eq!(braces_escaped("m! { a }"), "m! {{ a }}");
    }

    #[test]
    fn a_retired_name_need_not_be_mounted() {
        let check = checked(
            &recorded(&["lapse_hold", "send_reminder"]),
            &["send_reminder"],
        );
        assert!(
            !check.contains("if ! mounted (\"send_reminder\")"),
            "{check}"
        );
    }

    #[test]
    fn a_name_beside_a_retired_one_must_still_be_mounted() {
        let check = checked(
            &recorded(&["lapse_hold", "send_reminder"]),
            &["send_reminder"],
        );
        assert!(check.contains("if ! mounted (\"lapse_hold\")"), "{check}");
    }

    #[test]
    fn a_retired_name_that_is_still_mounted_fails_the_build() {
        let check = checked(&recorded(&["send_reminder"]), &["send_reminder"]);
        assert!(
            check.contains("if mounted (\"send_reminder\")")
                && check.contains("both mounted and retired in `mount_jobs!`"),
            "{check}"
        );
    }

    #[test]
    fn the_mounted_names_are_those_of_the_listed_markers() {
        let check = checked(&RecordedNames::empty(StoredNameKind::Job), &[]);
        assert!(
            check.contains("const MOUNTED : & [& str] = & [< LapseHold as JobFunction > :: NAME]"),
            "{check}"
        );
    }

    #[test]
    fn a_crate_that_recorded_nothing_has_nothing_to_fail_for() {
        let check = checked(&RecordedNames::empty(StoredNameKind::Job), &[]);
        assert!(
            !check.contains("panic") && !check.contains("include_str"),
            "{check}"
        );
    }
}
