//! The stored names an app recorded in its committed `names.lock`, and the check a mount macro
//! makes of its list against them.

use std::path::Path;

use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use syn::LitStr;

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
    /// When the file cannot be read, or holds a line that is not `<kind> <name>`.
    pub(crate) fn of_this_crate(declaration: NamedDeclaration) -> syn::Result<Self> {
        let Ok(dir) = std::env::var("CARGO_MANIFEST_DIR") else {
            return Ok(Self::default());
        };
        Self::read(&Path::new(&dir).join(FILE), declaration)
    }

    /// The names of `declaration` in the file at `path`; none when there is no such file.
    fn read(path: &Path, declaration: NamedDeclaration) -> syn::Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let refused = |problem: String| {
            syn::Error::new(Span::call_site(), format!("{}: {problem}", path.display()))
        };
        let text = std::fs::read_to_string(path).map_err(|error| refused(error.to_string()))?;
        Ok(Self {
            file: Some(path.display().to_string()),
            names: names_of(&text, declaration).map_err(refused)?,
        })
    }

    /// The check of a mount list: a constant that fails the build for each recorded name that
    /// is neither among `mounted`, the name of each listed marker, nor in `retired`, and for
    /// each retired name that is still mounted.
    pub(crate) fn check(
        &self,
        declaration: NamedDeclaration,
        mount_macro: &str,
        mounted: &[TokenStream2],
        retired: &[LitStr],
    ) -> TokenStream2 {
        let retired_names: Vec<String> = retired.iter().map(LitStr::value).collect();
        let vanished = self
            .names
            .iter()
            .filter(|name| !retired_names.contains(name))
            .map(|name| {
                let message = braces_escaped(&vanished_message(declaration, mount_macro, name));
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
fn vanished_message(declaration: NamedDeclaration, mount_macro: &str, name: &str) -> String {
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
    let wanted = declaration.to_string();
    let mut names = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut words = line.split_whitespace();
        match (words.next(), words.next(), words.next()) {
            (Some(kind @ ("job" | "slice" | "projection")), Some(name), None) => {
                if kind == wanted {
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
                "mount_jobs",
                &[quote!(<LapseHold as JobFunction>::NAME)],
                &retired,
            )
            .to_string()
    }

    #[test]
    fn the_names_of_one_kind_are_read_in_order_past_comments_and_blank_lines() {
        let text = "# written by fun\n\njob lapse_hold\nslice mine\njob invoice.reminder\n";
        assert_eq!(
            names_of(text, NamedDeclaration::Job),
            Ok(vec!["lapse_hold".to_owned(), "invoice.reminder".to_owned()])
        );
        assert_eq!(
            names_of(text, NamedDeclaration::Slice),
            Ok(vec!["mine".to_owned()])
        );
        assert_eq!(names_of(text, NamedDeclaration::Projection), Ok(vec![]));
    }

    #[test]
    fn a_line_that_is_not_a_kind_and_a_name_is_refused_with_its_number() {
        let problem = names_of("job lapse_hold\ntable holds\n", NamedDeclaration::Job)
            .expect_err("`table` is no kind");
        assert!(problem.contains("line 2 is `table holds`"), "{problem}");
        let problem =
            names_of("job a b\n", NamedDeclaration::Slice).expect_err("two names on one line");
        assert!(problem.contains("line 1"), "{problem}");
    }

    #[test]
    fn a_crate_without_the_file_has_recorded_nothing() {
        let dir = TempDir::new().expect("tempdir");
        let read = RecordedNames::read(&dir.path().join(FILE), NamedDeclaration::Job)
            .expect("no file is no error");
        assert_eq!(read, RecordedNames::default());
    }

    #[test]
    fn the_file_is_read_and_followed_by_the_build() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join(FILE);
        fs::write(&path, "job lapse_hold\n").expect("write");
        let read = RecordedNames::read(&path, NamedDeclaration::Job).expect("readable");
        assert_eq!(read.names, ["lapse_hold"]);
        let check = checked(&read, &[]);
        assert!(check.contains("include_str !"), "{check}");
        assert!(check.contains(&path.display().to_string()), "{check}");
    }

    #[test]
    fn a_file_that_cannot_be_parsed_is_refused_naming_it() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join(FILE);
        fs::write(&path, "lapse_hold\n").expect("write");
        let refusal = RecordedNames::read(&path, NamedDeclaration::Job)
            .expect_err("a bare name is refused")
            .to_string();
        assert!(refusal.contains(&path.display().to_string()), "{refusal}");
        assert!(refusal.contains("line 1"), "{refusal}");
    }

    #[test]
    fn each_recorded_name_must_be_mounted_and_its_failure_names_it_and_both_fixes() {
        let check = checked(&recorded(&["lapse_hold", "send_reminder"]), &[]);
        assert!(check.contains("if ! mounted (\"lapse_hold\")"), "{check}");
        assert!(
            check.contains("if ! mounted (\"send_reminder\")"),
            "{check}"
        );
        let message = vanished_message(NamedDeclaration::Job, "mount_jobs", "send_reminder");
        assert!(
            message.contains("the job `send_reminder` is recorded in names.lock"),
            "{message}"
        );
        assert!(message.contains("`name = \"send_reminder\"`"), "{message}");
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
    fn a_retired_name_need_not_be_mounted_and_must_not_be() {
        let check = checked(
            &recorded(&["lapse_hold", "send_reminder"]),
            &["send_reminder"],
        );
        assert!(check.contains("if ! mounted (\"lapse_hold\")"), "{check}");
        assert!(
            !check.contains("if ! mounted (\"send_reminder\")"),
            "{check}"
        );
        assert!(check.contains("if mounted (\"send_reminder\")"), "{check}");
        assert!(check.contains("both mounted and retired"), "{check}");
    }

    #[test]
    fn the_mounted_names_are_those_of_the_listed_markers() {
        let check = checked(&RecordedNames::default(), &[]);
        assert!(
            check.contains("const MOUNTED : & [& str] = & [< LapseHold as JobFunction > :: NAME]"),
            "{check}"
        );
        assert!(!check.contains("panic"), "{check}");
        assert!(!check.contains("include_str"), "{check}");
    }
}
