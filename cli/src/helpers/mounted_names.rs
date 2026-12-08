//! [`MountedNames`]: the stored names an app mounts, read from sources without building.

use std::collections::BTreeSet;
use std::fs::{read_dir, read_to_string};
use std::path::Path;

use syn::ext::IdentExt;
use syn::parse::{ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::{
    Attribute, Expr, ExprLit, Ident, Item, ItemFn, ItemMod, Lit, LitStr, Macro, Meta, Token,
    bracketed,
};
use tracing::{debug, instrument};

use super::{Project, StoredName, StoredNameKind};
use crate::CliError;

/// The stored names of the jobs, slices and projections an app mounts.
///
/// The mount lists are read from the app crate's sources, and each listed marker is traced to
/// the `#[job]`, `#[slice]` or `#[projection]` function that declares it, in the app or in one
/// of the project's `domain/` and `crates/` crates. A name is the function's, or the one its
/// attribute gives, as the macros have it.
#[derive(Debug, Default)]
pub(crate) struct MountedNames {
    names: BTreeSet<StoredName>,
    unknown: Vec<String>,
}

impl MountedNames {
    /// The names `app` mounts.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when a source directory or file cannot be read.
    #[instrument(skip(project), fields(root = %project.root().display()))]
    pub(crate) fn of_app(project: &Project, app: &str) -> Result<Self, CliError> {
        let app_dir = project.app_dir(app);
        let mut sources = Sources::default();
        for dir in [project.domain_dir(), project.root().join("crates")] {
            sources.read_tree(&dir, None)?;
        }
        sources.read_tree(&app_dir, None)?;
        let app_crate = package_name(&app_dir);

        let mut mounted = Self::default();
        // The lists of the app crate itself: a crate nested in it, as its islands, is its own.
        let lists = sources
            .mounts
            .iter()
            .filter(|mount| Some(mount.krate.as_str()) == app_crate.as_deref());
        for mount in lists {
            match sources.name_of(mount, app_crate.as_deref()) {
                Ok(name) => {
                    mounted.names.insert(StoredName::new(mount.kind, name));
                }
                Err(why) => mounted.unknown.push(format!(
                    "`{}` in `{}!`: {why}",
                    mount.path.join("::"),
                    mount.kind.mount_macro()
                )),
            }
        }
        Ok(mounted)
    }

    /// The names, in order.
    pub(crate) fn names(&self) -> &BTreeSet<StoredName> {
        &self.names
    }

    /// Each listed marker whose name could not be told, with why.
    pub(crate) fn unknown(&self) -> &[String] {
        &self.unknown
    }
}

/// A function declared with `#[job]`, `#[slice]` or `#[projection]`.
#[derive(Debug)]
struct Declaration {
    kind: StoredNameKind,
    /// The crate that declares it, as code names it.
    krate: String,
    marker: String,
    name: String,
}

/// A marker listed in a mount macro.
#[derive(Debug)]
struct Mount {
    kind: StoredNameKind,
    /// The crate whose list it is in.
    krate: String,
    path: Vec<String>,
}

/// What the sources read so far declare and mount.
#[derive(Debug, Default)]
struct Sources {
    declarations: Vec<Declaration>,
    mounts: Vec<Mount>,
}

impl Sources {
    /// Reads every `.rs` file under `dir` that belongs to a crate; `krate` is the crate `dir`
    /// lies in, when a directory above it holds a `Cargo.toml`. A directory that is not there
    /// reads as empty.
    fn read_tree(&mut self, dir: &Path, krate: Option<&str>) -> Result<(), CliError> {
        if !dir.is_dir() {
            return Ok(());
        }
        let own = package_name(dir);
        let krate = own.as_deref().or(krate);
        let mut entries = Vec::new();
        for entry in read_dir(dir).map_err(|e| CliError::file_io(dir, e))? {
            entries.push(entry.map_err(|e| CliError::file_io(dir, e))?.path());
        }
        entries.sort();
        for path in entries {
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            let directory = path.is_dir();
            let skipped = file_name.starts_with('.') || file_name == "target";
            if directory && !skipped {
                self.read_tree(&path, krate)?;
            } else if !directory
                && let Some(krate) = krate
                && path.extension().is_some_and(|extension| extension == "rs")
            {
                self.read_file(&path, krate)?;
            }
        }
        Ok(())
    }

    /// Reads the declarations and mount lists of the source file at `path`, one of `krate`'s.
    /// A file that does not parse is cargo's to report and is skipped.
    fn read_file(&mut self, path: &Path, krate: &str) -> Result<(), CliError> {
        let text = read_to_string(path).map_err(|e| CliError::file_io(path, e))?;
        let Ok(file) = syn::parse_file(&text) else {
            debug!(path = %path.display(), "skipped a file that does not parse");
            return Ok(());
        };
        self.read_items(&file.items, krate);
        Ok(())
    }

    fn read_items(&mut self, items: &[Item], krate: &str) {
        for item in items {
            match item {
                Item::Fn(function) => self.declarations.extend(declaration(function, krate)),
                Item::Macro(invocation) => self.read_mounts(&invocation.mac, krate),
                Item::Mod(ItemMod {
                    content: Some((_, items)),
                    ..
                }) => self.read_items(items, krate),
                _ => {}
            }
        }
    }

    /// Keeps what `invocation` mounts when it is one of the three mount lists.
    fn read_mounts(&mut self, invocation: &Macro, krate: &str) {
        let kind = invocation
            .path
            .segments
            .last()
            .and_then(|last| StoredNameKind::of_mount_macro(&last.ident.to_string()));
        let Some(kind) = kind else {
            return;
        };
        let Ok(paths) = listed_markers.parse2(invocation.tokens.clone()) else {
            return;
        };
        self.mounts.extend(paths.into_iter().map(|path| Mount {
            kind,
            krate: krate.to_owned(),
            path,
        }));
    }

    /// The stored name of the declaration `mount` lists, or why it cannot be told.
    ///
    /// A path that starts with a crate's name is looked up in that crate, and one that does
    /// not in `app_crate` first; a marker found nowhere that way is looked up in every crate.
    fn name_of(&self, mount: &Mount, app_crate: Option<&str>) -> Result<String, String> {
        let attribute = mount.kind.word();
        let Some(marker) = mount.path.last() else {
            return Err("it names nothing".to_owned());
        };
        let declared: Vec<&Declaration> = self
            .declarations
            .iter()
            .filter(|declaration| declaration.kind == mount.kind && &declaration.marker == marker)
            .collect();
        let first = mount.path.first().filter(|_| mount.path.len() > 1);
        let near = match first.map(String::as_str) {
            Some("crate" | "self" | "super") | None => app_crate,
            Some(krate) => Some(krate),
        };
        let nearby: Vec<&Declaration> = declared
            .iter()
            .copied()
            .filter(|declaration| near == Some(declaration.krate.as_str()))
            .collect();
        let candidates = if nearby.is_empty() { declared } else { nearby };
        let names: BTreeSet<&str> = candidates
            .iter()
            .map(|declaration| declaration.name.as_str())
            .collect();
        let mut names = names.into_iter();
        match (names.next(), names.next()) {
            (Some(name), None) => Ok(name.to_owned()),
            (None, _) => Err(format!(
                "no `#[{attribute}]` function was found that declares `{marker}`"
            )),
            (Some(one), Some(other)) => Err(format!(
                "several `#[{attribute}]` functions declare a `{marker}`, as `{one}` and as \
                 `{other}`"
            )),
        }
    }
}

/// The declaration `function` makes, when it carries `#[job]`, `#[slice]` or `#[projection]`
/// with arguments that can be read.
fn declaration(function: &ItemFn, krate: &str) -> Option<Declaration> {
    let (kind, attribute) = function.attrs.iter().find_map(|attribute| {
        let last = attribute.path().segments.last()?;
        let kind = StoredNameKind::of_word(&last.ident.to_string())?;
        Some((kind, attribute))
    })?;
    let function_name = function.sig.ident.unraw().to_string();
    let Ok(given) = given_name(attribute) else {
        debug!(function = %function_name, "skipped a declaration whose arguments do not parse");
        return None;
    };
    Some(Declaration {
        kind,
        krate: krate.to_owned(),
        marker: marker_of(&function_name),
        name: given.unwrap_or(function_name),
    })
}

/// The name `attribute` gives its declaration: `name = "…"`, or the name alone as its last
/// argument.
fn given_name(attribute: &Attribute) -> syn::Result<Option<String>> {
    if matches!(attribute.meta, Meta::Path(_)) {
        return Ok(None);
    }
    let arguments = attribute.parse_args_with(Punctuated::<Expr, Token![,]>::parse_terminated)?;
    let mut given = None;
    for argument in &arguments {
        match argument {
            Expr::Assign(assign) => {
                if let (Expr::Path(key), Some(name)) = (&*assign.left, string_of(&assign.right))
                    && key.path.is_ident("name")
                {
                    given = Some(name);
                }
            }
            other => {
                if let Some(name) = string_of(other) {
                    given = Some(name);
                }
            }
        }
    }
    Ok(given)
}

fn string_of(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Str(text),
            ..
        }) => Some(text.value()),
        _ => None,
    }
}

/// The marker type a function macro names after `function`, as the macros do: each word
/// between underscores capitalised.
fn marker_of(function: &str) -> String {
    function
        .split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut letters = word.chars();
            match letters.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + letters.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

/// The marker paths a mount list holds, past its `retired = ["…"]`.
fn listed_markers(input: ParseStream) -> syn::Result<Vec<Vec<String>>> {
    let mut markers = Vec::new();
    while !input.is_empty() {
        if input.peek(Ident) && input.peek2(Token![=]) {
            input.parse::<Ident>()?;
            input.parse::<Token![=]>()?;
            let content;
            bracketed!(content in input);
            content.parse_terminated(|name| name.parse::<LitStr>(), Token![,])?;
        } else {
            let path: syn::Path = input.parse()?;
            markers.push(
                path.segments
                    .iter()
                    .map(|segment| segment.ident.to_string())
                    .collect(),
            );
        }
        if !input.is_empty() {
            input.parse::<Token![,]>()?;
        }
    }
    Ok(markers)
}

/// The name code gives the crate whose `Cargo.toml` is in `dir`; none when `dir` holds no
/// manifest that names a package.
fn package_name(dir: &Path) -> Option<String> {
    let text = read_to_string(dir.join("Cargo.toml")).ok()?;
    let manifest: toml::Table = toml::from_str(&text).ok()?;
    let name = manifest.get("package")?.get("name")?.as_str()?;
    Some(name.replace('-', "_"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    /// A project with the app `www`, whose library is `lib`, and each of `files` under its
    /// root.
    fn project(lib: &str, files: &[(&str, &str)]) -> (TempDir, Project) {
        let tmp = TempDir::new().expect("tempdir");
        let write = |relative: &str, text: &str| {
            let path = tmp.path().join(relative);
            fs::create_dir_all(path.parent().expect("a parent")).expect("dirs");
            fs::write(path, text).expect("write");
        };
        write("fun.toml", "[project]\nname = \"shop\"\n");
        write("apps/www/Cargo.toml", "[package]\nname = \"www\"\n");
        write("apps/www/src/lib.rs", lib);
        for (relative, text) in files {
            write(relative, text);
        }
        let project = Project::discover_from(tmp.path()).expect("discoverable");
        (tmp, project)
    }

    const DOMAIN_MANIFEST: (&str, &str) = (
        "domain/shop/Cargo.toml",
        "[package]\nname = \"domain-shop\"\n",
    );

    fn lines(mounted: &MountedNames) -> Vec<String> {
        mounted.names().iter().map(StoredName::line).collect()
    }

    #[test]
    fn an_app_that_mounts_nothing_has_no_names() {
        let (_tmp, project) = project(
            "fundamental::mount_slices! {}\nfundamental::mount_projections! {}\n",
            &[],
        );
        let mounted = MountedNames::of_app(&project, "www").expect("readable");
        assert!(mounted.names().is_empty());
        assert!(mounted.unknown().is_empty());
    }

    #[test]
    fn a_mounted_marker_is_named_after_its_function_in_a_domain_crate() {
        let (_tmp, project) = project(
            "fundamental::mount_jobs! { domain_shop::jobs::LapseHold }\n\
             fundamental::mount_slices! { domain_shop::slices::Mine }\n\
             fundamental::mount_projections! { domain_shop::SummarizeChannel }\n",
            &[
                DOMAIN_MANIFEST,
                (
                    "domain/shop/src/jobs.rs",
                    "#[fundamental::job]\nasync fn lapse_hold() {}\n",
                ),
                (
                    "domain/shop/src/slices.rs",
                    "#[slice(Animal)]\nasync fn mine() {}\n",
                ),
                (
                    "domain/shop/src/lib.rs",
                    "pub mod jobs;\n#[projection(Summary, sources(Message))]\n\
                     async fn summarize_channel() {}\n",
                ),
            ],
        );
        let mounted = MountedNames::of_app(&project, "www").expect("readable");
        assert_eq!(
            lines(&mounted),
            [
                "job lapse_hold",
                "projection summarize_channel",
                "slice mine"
            ]
        );
        assert!(mounted.unknown().is_empty(), "{:?}", mounted.unknown());
    }

    #[test]
    fn a_given_name_is_the_stored_name_keyed_or_alone() {
        let (_tmp, project) = project(
            "fundamental::mount_jobs! { ExpireHold }\n\
             fundamental::mount_slices! { InMyHerd, Theirs }\n\
             fundamental::mount_projections! { CountMessages }\n\
             #[job(isolation = Serializable, name = \"hold.lapse\")]\nasync fn expire_hold() {}\n\
             #[slice(Animal, name = \"herd\")]\nasync fn in_my_herd() {}\n\
             #[slice(Animal, \"others\")]\nasync fn theirs() {}\n\
             #[projection(Summary, sources(Message), \"message_totals\")]\n\
             async fn count_messages() {}\n",
            &[],
        );
        let mounted = MountedNames::of_app(&project, "www").expect("readable");
        assert_eq!(
            lines(&mounted),
            [
                "job hold.lapse",
                "projection message_totals",
                "slice herd",
                "slice others"
            ]
        );
    }

    #[test]
    fn a_declared_function_that_is_not_mounted_is_not_a_mounted_name() {
        let (_tmp, project) = project(
            "fundamental::mount_jobs! { LapseHold }\n\
             #[job]\nasync fn lapse_hold() {}\n#[job]\nasync fn send_reminder() {}\n",
            &[],
        );
        let mounted = MountedNames::of_app(&project, "www").expect("readable");
        assert_eq!(lines(&mounted), ["job lapse_hold"]);
    }

    #[test]
    fn retired_names_in_a_list_are_not_markers() {
        let (_tmp, project) = project(
            "fundamental::mount_jobs! { LapseHold, retired = [\"send_reminder\"] }\n\
             #[job]\nasync fn lapse_hold() {}\n",
            &[],
        );
        let mounted = MountedNames::of_app(&project, "www").expect("readable");
        assert_eq!(lines(&mounted), ["job lapse_hold"]);
        assert!(mounted.unknown().is_empty(), "{:?}", mounted.unknown());
    }

    #[test]
    fn a_list_in_a_module_of_the_app_and_a_raw_function_name_are_read() {
        let (_tmp, project) = project(
            "mod sync {\n    fundamental::mount_slices! { Type }\n\
             #[slice(Animal)]\n    async fn r#type() {}\n}\n",
            &[],
        );
        let mounted = MountedNames::of_app(&project, "www").expect("readable");
        assert_eq!(lines(&mounted), ["slice type"]);
    }

    #[test]
    fn a_marker_is_looked_up_in_the_crate_its_path_starts_with() {
        let (_tmp, project) = project(
            "fundamental::mount_slices! { domain_shop::slices::Mine, crate::Mine }\n\
             #[slice(Animal, name = \"ours\")]\nasync fn mine() {}\n",
            &[
                DOMAIN_MANIFEST,
                (
                    "domain/shop/src/slices.rs",
                    "#[slice(Animal)]\nasync fn mine() {}\n",
                ),
            ],
        );
        let mounted = MountedNames::of_app(&project, "www").expect("readable");
        assert_eq!(lines(&mounted), ["slice mine", "slice ours"]);
        assert!(mounted.unknown().is_empty(), "{:?}", mounted.unknown());
    }

    #[test]
    fn a_marker_no_function_declares_is_unknown_and_named() {
        let (_tmp, project) = project(
            "fundamental::mount_jobs! { domain_shop::jobs::LapseHold }\n",
            &[],
        );
        let mounted = MountedNames::of_app(&project, "www").expect("readable");
        assert!(mounted.names().is_empty());
        let [unknown] = mounted.unknown() else {
            panic!("one unknown marker: {:?}", mounted.unknown());
        };
        assert!(
            unknown.contains("`domain_shop::jobs::LapseHold` in `mount_jobs!`"),
            "{unknown}"
        );
        assert!(unknown.contains("no `#[job]` function"), "{unknown}");
    }

    #[test]
    fn a_marker_two_crates_declare_under_two_names_is_unknown_without_a_crate_to_look_in() {
        let (_tmp, project) = project(
            "use domain_shop::slices::Mine;\nfundamental::mount_slices! { Mine }\n",
            &[
                DOMAIN_MANIFEST,
                (
                    "domain/shop/src/slices.rs",
                    "#[slice(Animal)]\nasync fn mine() {}\n",
                ),
                ("crates/extra/Cargo.toml", "[package]\nname = \"extra\"\n"),
                (
                    "crates/extra/src/lib.rs",
                    "#[slice(Animal, name = \"theirs\")]\nasync fn mine() {}\n",
                ),
            ],
        );
        let mounted = MountedNames::of_app(&project, "www").expect("readable");
        assert!(mounted.names().is_empty());
        let [unknown] = mounted.unknown() else {
            panic!("one unknown marker: {:?}", mounted.unknown());
        };
        assert!(
            unknown.contains("several `#[slice]` functions"),
            "{unknown}"
        );
    }

    #[test]
    fn a_crate_nested_in_the_app_keeps_its_lists_to_itself() {
        let (_tmp, project) = project(
            "fundamental::mount_slices! { Mine }\n#[slice(Animal)]\nasync fn mine() {}\n\
             #[slice(Animal)]\nasync fn theirs() {}\n",
            &[
                (
                    "apps/www/islands/Cargo.toml",
                    "[package]\nname = \"www-islands\"\n",
                ),
                (
                    "apps/www/islands/src/lib.rs",
                    "fundamental::mount_slices! { www::Mine, www::Theirs }\n",
                ),
            ],
        );
        let mounted = MountedNames::of_app(&project, "www").expect("readable");
        assert_eq!(lines(&mounted), ["slice mine"]);
    }

    #[test]
    fn another_apps_lists_and_build_output_are_not_read() {
        let (_tmp, project) = project(
            "fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n",
            &[
                ("apps/api/Cargo.toml", "[package]\nname = \"api\"\n"),
                (
                    "apps/api/src/lib.rs",
                    "fundamental::mount_jobs! { Other }\n#[job]\nasync fn other() {}\n",
                ),
                (
                    "apps/www/target/debug/build/out.rs",
                    "fundamental::mount_jobs! { Built }\n#[job]\nasync fn built() {}\n",
                ),
            ],
        );
        let mounted = MountedNames::of_app(&project, "www").expect("readable");
        assert_eq!(lines(&mounted), ["job lapse_hold"]);
        assert!(mounted.unknown().is_empty(), "{:?}", mounted.unknown());
    }

    #[test]
    fn a_source_file_that_does_not_parse_is_skipped() {
        let (_tmp, project) = project(
            "fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n",
            &[("apps/www/src/broken.rs", "fn half(")],
        );
        let mounted = MountedNames::of_app(&project, "www").expect("readable");
        assert_eq!(lines(&mounted), ["job lapse_hold"]);
    }
}
