//! [`MountLists`]: where a crate's sources invoke one of the mount macros.

use std::fs::{read_dir, read_to_string};
use std::path::Path;

use syn::{Item, ItemMod, parse_file};

use super::named_declaration::NamedDeclaration;

/// The lists of one mount macro in a crate's sources: the file each is in, by its path under
/// the crate's `src`.
///
/// A crate's `names.lock` is checked against one list of each kind, since a mount macro sees
/// its own list only: with two, each would report the names of the other as no longer mounted.
///
/// Lists are counted as written, not as compiled, which is how `fun` reads the names it
/// records: one under a `#[cfg]`, or in a file of another target, counts. The same directories
/// are read as `fun` reads: hidden ones and `target` are not.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct MountLists {
    files: Vec<String>,
}

impl MountLists {
    /// The lists of `declaration`'s mount macro in the sources under `src`, in the order of
    /// their paths. A directory that is not there holds none, and a file that does not parse
    /// is the compiler's to report.
    ///
    /// # Errors
    /// The path and the cause, when a directory or a file cannot be read.
    pub(crate) fn under(src: &Path, declaration: NamedDeclaration) -> Result<Self, String> {
        let mut lists = Self::default();
        if src.is_dir() {
            lists.read_dir(src, src, declaration.mount_macro())?;
        }
        Ok(lists)
    }

    /// Why a crate with a `names.lock` cannot be checked, when it holds several lists.
    pub(crate) fn refusal(&self, declaration: NamedDeclaration) -> Option<String> {
        if self.files.len() < 2 {
            return None;
        }
        let mount_macro = declaration.mount_macro();
        Some(format!(
            "this crate has {} `{mount_macro}!` lists (in {}) and a names.lock, whose \
             {declaration} names are checked against one list: each list would report the names \
             of the others as no longer mounted. Mount every {declaration} of the crate from one \
             `{mount_macro}!`",
            self.files.len(),
            self.files.join(", ")
        ))
    }

    fn read_dir(&mut self, dir: &Path, src: &Path, mount_macro: &str) -> Result<(), String> {
        let unreadable = |error| format!("{}: {error}", dir.display());
        let mut entries = Vec::new();
        for entry in read_dir(dir).map_err(unreadable)? {
            entries.push(entry.map_err(unreadable)?.path());
        }
        entries.sort();
        for path in entries {
            let directory = path.is_dir();
            if directory && !is_skipped(&path) {
                self.read_dir(&path, src, mount_macro)?;
            } else if !directory && path.extension().is_some_and(|extension| extension == "rs") {
                self.read_file(&path, src, mount_macro)?;
            }
        }
        Ok(())
    }

    fn read_file(&mut self, path: &Path, src: &Path, mount_macro: &str) -> Result<(), String> {
        let text = read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let Ok(file) = parse_file(&text) else {
            return Ok(());
        };
        let shown = path.strip_prefix(src).unwrap_or(path).display().to_string();
        for _ in 0..lists_in(&file.items, mount_macro) {
            self.files.push(shown.clone());
        }
        Ok(())
    }
}

/// Whether the directory at `path` is one `fun` does not read either: a hidden one, or build
/// output.
fn is_skipped(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.') || name == "target")
}

/// How many invocations of `mount_macro` are among `items` and the modules written in them.
fn lists_in(items: &[Item], mount_macro: &str) -> usize {
    items
        .iter()
        .map(|item| match item {
            Item::Macro(invocation) => usize::from(
                invocation
                    .mac
                    .path
                    .segments
                    .last()
                    .is_some_and(|last| last.ident == mount_macro),
            ),
            Item::Mod(ItemMod {
                content: Some((_, items)),
                ..
            }) => lists_in(items, mount_macro),
            _ => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    /// A crate's `src` holding each of `files`.
    fn src_with(files: &[(&str, &str)]) -> TempDir {
        let src = TempDir::new().expect("tempdir");
        for (relative, text) in files {
            let path = src.path().join(relative);
            fs::create_dir_all(path.parent().expect("a parent")).expect("dirs");
            fs::write(path, text).expect("write");
        }
        src
    }

    fn slices_under(src: &TempDir) -> MountLists {
        MountLists::under(src.path(), NamedDeclaration::Slice).expect("readable")
    }

    #[test]
    fn a_crate_without_sources_has_no_list() {
        let dir = TempDir::new().expect("tempdir");
        let lists = MountLists::under(&dir.path().join("src"), NamedDeclaration::Slice);
        assert_eq!(lists, Ok(MountLists::default()));
    }

    #[test]
    fn a_list_is_found_in_the_file_that_holds_it() {
        let src = src_with(&[("lib.rs", "fundamental::mount_slices! { Mine }\n")]);
        assert_eq!(slices_under(&src).files, ["lib.rs"]);
    }

    #[test]
    fn a_list_in_a_module_written_in_a_file_is_found() {
        let src = src_with(&[("lib.rs", "mod sync {\n    mount_slices! { Mine }\n}\n")]);
        assert_eq!(slices_under(&src).files, ["lib.rs"]);
    }

    #[test]
    fn lists_in_two_files_are_both_found_in_the_order_of_their_paths() {
        let src = src_with(&[
            ("web/sync.rs", "mount_slices! { Theirs }\n"),
            ("api.rs", "mount_slices! { Mine }\n"),
        ]);
        let found = slices_under(&src).files;
        let web = Path::new("web").join("sync.rs").display().to_string();
        assert_eq!(found, ["api.rs".to_owned(), web]);
    }

    #[test]
    fn a_list_under_a_cfg_is_counted_as_written() {
        let src = src_with(&[(
            "lib.rs",
            "#[cfg(feature = \"eu\")]\nmount_slices! { Mine }\n\
             #[cfg(test)]\nmod tests {\n    mount_slices! { Theirs }\n}\n",
        )]);
        assert_eq!(slices_under(&src).files, ["lib.rs", "lib.rs"]);
    }

    #[test]
    fn a_list_in_a_file_of_another_target_is_counted_as_written() {
        let src = src_with(&[
            ("bin/worker.rs", "mount_slices! { Theirs }\n"),
            ("lib.rs", "mount_slices! { Mine }\n"),
        ]);
        assert_eq!(slices_under(&src).files.len(), 2);
    }

    #[test]
    fn hidden_directories_and_build_output_are_not_read_as_fun_does_not_read_them() {
        let src = src_with(&[
            (".old/lib.rs", "mount_slices! { Theirs }\n"),
            ("target/lib.rs", "mount_slices! { Theirs }\n"),
            ("lib.rs", "mount_slices! { Mine }\n"),
        ]);
        assert_eq!(slices_under(&src).files, ["lib.rs"]);
    }

    #[test]
    fn the_list_of_another_mount_macro_is_not_counted() {
        let src = src_with(&[(
            "lib.rs",
            "mount_slices! { Mine }\nmount_jobs! { LapseHold }\nmount_device_slices! { Mine }\n",
        )]);
        assert_eq!(slices_under(&src).files, ["lib.rs"]);
    }

    #[test]
    fn a_file_that_does_not_parse_holds_no_list() {
        let src = src_with(&[("lib.rs", "mount_slices! { Mine }\nfn half(")]);
        assert!(slices_under(&src).files.is_empty());
    }

    #[test]
    fn one_list_is_not_refused() {
        let src = src_with(&[("lib.rs", "mount_slices! { Mine }\n")]);
        assert_eq!(slices_under(&src).refusal(NamedDeclaration::Slice), None);
    }

    #[test]
    fn two_lists_are_refused_naming_the_macro_and_where_they_are() {
        let src = src_with(&[
            ("api.rs", "mount_slices! { Mine }\n"),
            ("lib.rs", "mount_slices! { Theirs }\n"),
        ]);
        let refusal = slices_under(&src)
            .refusal(NamedDeclaration::Slice)
            .expect("two lists");
        assert!(
            refusal.contains("2 `mount_slices!` lists (in api.rs, lib.rs)"),
            "{refusal}"
        );
    }

    #[test]
    fn the_refusal_tells_to_mount_from_one_list() {
        let src = src_with(&[("lib.rs", "mount_jobs! { A }\nmount_jobs! { B }\n")]);
        let refusal = MountLists::under(src.path(), NamedDeclaration::Job)
            .expect("readable")
            .refusal(NamedDeclaration::Job)
            .expect("two lists");
        assert!(
            refusal.contains("Mount every job of the crate from one `mount_jobs!`"),
            "{refusal}"
        );
    }
}
