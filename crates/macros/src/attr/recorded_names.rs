//! The stored names an app recorded in its committed `names.lock`, and the check a mount macro
//! makes of its list against them.

use std::env::var;
use std::fs::read_to_string;
use std::path::Path;

use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use syn::{Error, LitStr};

use super::mount_lists::MountLists;
use super::named_declaration::NamedDeclaration;

/// The committed file, beside the app crate's `Cargo.toml`.
pub(crate) const FILE: &str = "names.lock";

/// The names of one kind of declaration that an app's `names.lock` holds.
///
/// `fun dev` and `fun build` write the file, a line `<kind> <name>` for each name the app
/// mounts; a blank line or one starting with `#` says nothing.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct RecordedNames {
    /// The file the names were read from, for the build to follow its changes.
    file: Option<String>,
    names: Vec<String>,
}

impl RecordedNames {
    /// The names of `declaration` recorded by the crate being compiled; none when it has no
    /// `names.lock`.
    ///
    /// # Errors
    /// When the file cannot be read, holds a line that is not `<kind> <name>`, or the crate
    /// has several lists of `declaration`'s mount macro to check it against.
    pub(crate) fn of_this_crate(declaration: NamedDeclaration) -> syn::Result<Self> {
        let Ok(dir) = var("CARGO_MANIFEST_DIR") else {
            return Ok(Self::default());
        };
        Self::of_crate(Path::new(&dir), declaration)
    }

    /// The names of `declaration` recorded by the crate at `dir`; none when it has no
    /// `names.lock`.
    fn of_crate(dir: &Path, declaration: NamedDeclaration) -> syn::Result<Self> {
        let path = dir.join(FILE);
        if !path.exists() {
            return Ok(Self::default());
        }
        let refused = |problem: String| Error::new(Span::call_site(), problem);
        let within = |problem: String| refused(format!("{}: {problem}", path.display()));
        let text = read_to_string(&path).map_err(|error| within(error.to_string()))?;
        let names = names_of(&text, declaration).map_err(within)?;
        let lists = MountLists::under(&dir.join("src"), declaration).map_err(refused)?;
        if let Some(refusal) = lists.refusal(declaration) {
            return Err(refused(refusal));
        }
        Ok(Self {
            file: Some(path.display().to_string()),
            names,
        })
    }

    /// The check of `declaration`'s mount list: a constant that fails the build for each
    /// recorded name that is neither among `mounted`, the name of each listed marker, nor in
    /// `retired`, and for each retired name that is still mounted.
    pub(crate) fn check(
        &self,
        declaration: NamedDeclaration,
        mounted: &[TokenStream2],
        retired: &[LitStr],
    ) -> TokenStream2 {
        let mount_macro = declaration.mount_macro();
        let retired_names: Vec<String> = retired.iter().map(LitStr::value).collect();
        let vanished = self
            .names
            .iter()
            .filter(|name| !retired_names.contains(name))
            .map(|name| {
                let message = braces_escaped(&vanished_message(declaration, name));
                quote! {
                    if !mounted(#name) {
                        ::core::panic!(#message);
                    }
                }
            });
        let kept = retired_names.iter().map(|name| {
            let message = braces_escaped(&format!(
                "the {declaration} `{name}` is both mounted and retired in `{mount_macro}!`; \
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
fn vanished_message(declaration: NamedDeclaration, name: &str) -> String {
    let mount_macro = declaration.mount_macro();
    format!(
        "the {declaration} `{name}` is recorded in {FILE} and `{mount_macro}!` no longer mounts \
         it, which strands what is stored under that name. If it was renamed, pin the old name \
         on the renamed function with `name = \"{name}\"`. If it is gone on purpose, list it as \
         retired: `{mount_macro}! {{ …, retired = [\"{name}\"] }}`"
    )
}

/// `message` as a format string that prints it as it is.
fn braces_escaped(message: &str) -> String {
    message.replace('{', "{{").replace('}', "}}")
}

/// The names `text` records for `declaration`, in its order.
fn names_of(text: &str, declaration: NamedDeclaration) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut words = line.split_whitespace();
        let kind = words.next().and_then(NamedDeclaration::of_word);
        match (kind, words.next(), words.next()) {
            (Some(kind), Some(name), None) => {
                if kind == declaration {
                    names.push(name.to_owned());
                }
            }
            _ => {
                return Err(format!(
                    "line {} is `{line}`, and a line is `job <name>`, `slice <name>` or \
                     `projection <name>`",
                    index.saturating_add(1)
                ));
            }
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn recorded(names: &[&str]) -> RecordedNames {
        RecordedNames {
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
            .check(
                NamedDeclaration::Job,
                &[quote!(<LapseHold as JobFunction>::NAME)],
                &retired,
            )
            .to_string()
    }

    /// A crate directory whose `names.lock` is `names`, with each of `sources` under `src`.
    fn crate_with(names: &str, sources: &[(&str, &str)]) -> TempDir {
        let dir = TempDir::new().expect("tempdir");
        fs::write(dir.path().join(FILE), names).expect("write");
        fs::create_dir_all(dir.path().join("src")).expect("src");
        for (file, text) in sources {
            fs::write(dir.path().join("src").join(file), text).expect("write");
        }
        dir
    }

    const TEXT: &str = "# written by fun\n\njob lapse_hold\nslice mine\njob invoice.reminder\n";

    #[test]
    fn the_names_of_one_kind_are_read_in_order_past_comments_and_blank_lines() {
        assert_eq!(
            names_of(TEXT, NamedDeclaration::Job),
            Ok(vec!["lapse_hold".to_owned(), "invoice.reminder".to_owned()])
        );
    }

    #[test]
    fn the_names_of_another_kind_are_left_out() {
        assert_eq!(
            names_of(TEXT, NamedDeclaration::Slice),
            Ok(vec!["mine".to_owned()])
        );
    }

    #[test]
    fn a_kind_the_file_does_not_name_has_no_names() {
        assert_eq!(names_of(TEXT, NamedDeclaration::Projection), Ok(vec![]));
    }

    #[test]
    fn a_line_whose_first_word_is_no_kind_is_refused_with_its_number() {
        let problem = names_of("job lapse_hold\ntable holds\n", NamedDeclaration::Job)
            .expect_err("`table` is no kind");
        assert!(problem.contains("line 2 is `table holds`"), "{problem}");
    }

    #[test]
    fn a_line_with_two_names_is_refused_with_its_number() {
        let problem =
            names_of("job a b\n", NamedDeclaration::Slice).expect_err("two names on one line");
        assert!(problem.contains("line 1"), "{problem}");
    }

    #[test]
    fn a_crate_without_the_file_has_recorded_nothing() {
        let dir = TempDir::new().expect("tempdir");
        let read = RecordedNames::of_crate(dir.path(), NamedDeclaration::Job)
            .expect("no file is no error");
        assert_eq!(read, RecordedNames::default());
    }

    #[test]
    fn the_names_the_file_holds_are_read() {
        let dir = crate_with("job lapse_hold\n", &[]);
        let read = RecordedNames::of_crate(dir.path(), NamedDeclaration::Job).expect("readable");
        assert_eq!(read.names, ["lapse_hold"]);
    }

    #[test]
    fn the_build_follows_the_file_it_read() {
        let dir = crate_with("job lapse_hold\n", &[]);
        let read = RecordedNames::of_crate(dir.path(), NamedDeclaration::Job).expect("readable");
        let check = checked(&read, &[]);
        let path = dir.path().join(FILE).display().to_string();
        assert!(
            check.contains("include_str !") && check.contains(&path),
            "{check}"
        );
    }

    #[test]
    fn a_file_that_cannot_be_parsed_is_refused_naming_it() {
        let dir = crate_with("lapse_hold\n", &[]);
        let refusal = RecordedNames::of_crate(dir.path(), NamedDeclaration::Job)
            .expect_err("a bare name is refused")
            .to_string();
        let path = dir.path().join(FILE).display().to_string();
        assert!(refusal.contains(&path), "{refusal}");
    }

    #[test]
    fn a_crate_with_the_file_and_one_list_of_the_kind_is_read() {
        let dir = crate_with(
            "slice mine\n",
            &[("lib.rs", "fundamental::mount_slices! { Mine }\n")],
        );
        let read = RecordedNames::of_crate(dir.path(), NamedDeclaration::Slice).expect("one list");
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
        let refusal = RecordedNames::of_crate(dir.path(), NamedDeclaration::Slice)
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
        let read = RecordedNames::of_crate(dir.path(), NamedDeclaration::Job).expect("one list");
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
        let message = vanished_message(NamedDeclaration::Job, "send_reminder");
        assert!(
            message.contains("the job `send_reminder` is recorded in names.lock"),
            "{message}"
        );
    }

    #[test]
    fn the_failure_of_a_vanished_name_tells_to_pin_it() {
        let message = vanished_message(NamedDeclaration::Job, "send_reminder");
        assert!(message.contains("`name = \"send_reminder\"`"), "{message}");
    }

    #[test]
    fn the_failure_of_a_vanished_name_tells_to_retire_it() {
        let message = vanished_message(NamedDeclaration::Job, "send_reminder");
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
        let check = checked(&RecordedNames::default(), &[]);
        assert!(
            check.contains("const MOUNTED : & [& str] = & [< LapseHold as JobFunction > :: NAME]"),
            "{check}"
        );
    }

    #[test]
    fn a_crate_that_recorded_nothing_has_nothing_to_fail_for() {
        let check = checked(&RecordedNames::default(), &[]);
        assert!(
            !check.contains("panic") && !check.contains("include_str"),
            "{check}"
        );
    }
}
