//! [`MountedNames`]: the stored names an app mounts, read from sources without building.

use std::collections::BTreeSet;
use std::path::Path;

use tracing::{instrument, warn};

use super::mount_sources::MountSources;
use super::{Project, StoredName, UnknownMount};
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
    unknown: Vec<UnknownMount>,
}

impl MountedNames {
    /// The names `app` mounts. An app whose directory holds no `Cargo.toml` that names a
    /// package mounts nothing, which is logged.
    ///
    /// # Errors
    /// [`CliError::FileIo`] when a source directory or file, or the app's `Cargo.toml`, cannot
    /// be read, and [`CliError::TomlSyntax`] when that manifest is not valid TOML.
    #[instrument(skip(project), fields(root = %project.root().display()))]
    pub(crate) fn of_app(project: &Project, app: &str) -> Result<Self, CliError> {
        let app_dir = project.app_dir(app);
        let mut sources = MountSources::default();
        for dir in [
            project.domain_dir(),
            project.root().join("crates"),
            app_dir.clone(),
        ] {
            sources.read_tree(&dir)?;
        }
        Ok(
            app_crate(&app_dir)?.map_or_else(Self::default, |app_crate| {
                Self::of_crate(&sources, &app_crate)
            }),
        )
    }

    /// What the lists of the crate `app_crate` mount, among `sources`: a crate nested in it,
    /// as its islands, is its own.
    fn of_crate(sources: &MountSources, app_crate: &str) -> Self {
        let mut mounted = Self::default();
        mounted
            .unknown
            .extend(sources.unread_of(app_crate).cloned());
        for mount in sources.mounts_of(app_crate) {
            match sources.name_of(mount, app_crate) {
                Ok(name) => {
                    mounted.names.insert(StoredName::new(mount.kind(), name));
                }
                Err(unknown) => mounted.unknown.push(unknown),
            }
        }
        mounted
    }

    /// The names, in order.
    pub(crate) fn names(&self) -> &BTreeSet<StoredName> {
        &self.names
    }

    /// Each listed marker, and each list, whose names could not be told, with why.
    pub(crate) fn unknown(&self) -> &[UnknownMount] {
        &self.unknown
    }
}

/// The crate of the app at `app_dir`. An app whose directory holds no `Cargo.toml` that names
/// a package has none, which is logged.
fn app_crate(app_dir: &Path) -> Result<Option<String>, CliError> {
    let krate = MountSources::crate_at(app_dir)?;
    if krate.is_none() {
        warn!(
            app_dir = %app_dir.display(),
            "the app has no Cargo.toml that names a package; none of its mount lists is read"
        );
    }
    Ok(krate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::{ShopProject, StoredNameKind};

    /// The shop project, whose app `www` has the library `lib`, with each of `files` under
    /// its root.
    fn shop(lib: &str, files: &[(&str, &str)]) -> ShopProject {
        let shop = ShopProject::new();
        shop.put("apps/www/src/lib.rs", lib);
        for (file, text) in files {
            shop.put(file, text);
        }
        shop
    }

    fn mounted_by_www(shop: &ShopProject) -> MountedNames {
        MountedNames::of_app(shop.project(), "www").expect("readable")
    }

    fn lines(mounted: &MountedNames) -> Vec<String> {
        mounted.names().iter().map(StoredName::line).collect()
    }

    #[test]
    fn an_app_that_mounts_nothing_has_no_names() {
        let shop = shop(
            "fundamental::mount_slices! {}\nfundamental::mount_projections! {}\n",
            &[],
        );
        let mounted = mounted_by_www(&shop);
        assert!(mounted.names().is_empty() && mounted.unknown().is_empty());
    }

    #[test]
    fn a_mounted_marker_is_named_after_its_function_in_a_domain_crate() {
        let shop = shop(
            "fundamental::mount_jobs! { domain_shop::jobs::LapseHold }\n\
             fundamental::mount_slices! { domain_shop::slices::Mine }\n\
             fundamental::mount_projections! { domain_shop::SummarizeChannel }\n",
            &[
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
        let mounted = mounted_by_www(&shop);
        assert_eq!(
            lines(&mounted),
            [
                "job lapse_hold",
                "projection summarize_channel",
                "slice mine"
            ],
            "{:?}",
            mounted.unknown()
        );
    }

    #[test]
    fn a_crate_whose_package_is_written_with_hyphens_is_found_by_its_name_in_code() {
        let shop = shop(
            "fundamental::mount_slices! { domain_shop::slices::Mine }\n",
            &[
                (
                    "domain/shop/Cargo.toml",
                    "[package]\nname = \"domain-shop\"\n",
                ),
                (
                    "domain/shop/src/slices.rs",
                    "#[slice(Animal)]\nasync fn mine() {}\n",
                ),
            ],
        );
        assert_eq!(lines(&mounted_by_www(&shop)), ["slice mine"]);
    }

    #[test]
    fn a_given_name_is_the_stored_name_keyed_or_alone() {
        let shop = shop(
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
        assert_eq!(
            lines(&mounted_by_www(&shop)),
            [
                "job hold.lapse",
                "projection message_totals",
                "slice herd",
                "slice others"
            ]
        );
    }

    #[test]
    fn a_job_with_every_is_stored_under_the_name_it_has_without_it() {
        let shop = shop(
            "fundamental::mount_jobs! { Sweep, SweepNamed, NamedSweep, SweepIsolated, Plain }\n\
             #[job(every = \"1m\")]\nasync fn sweep() {}\n\
             #[job(every = \"90s\", name = \"sweep.named\")]\nasync fn sweep_named() {}\n\
             #[job(name = \"named.sweep\", every = \"2h\")]\nasync fn named_sweep() {}\n\
             #[job(every = \"1d\", isolation = Serializable)]\nasync fn sweep_isolated() {}\n\
             #[job(isolation = Serializable)]\nasync fn plain() {}\n",
            &[],
        );
        let names = lines(&mounted_by_www(&shop));
        assert_eq!(
            names,
            [
                "job named.sweep",
                "job plain",
                "job sweep",
                "job sweep.named",
                "job sweep_isolated"
            ]
        );
        assert!(names.iter().all(|name| {
            !["1m", "90s", "2h", "1d"]
                .iter()
                .any(|text| name.contains(text))
        }));
    }

    #[test]
    fn adding_or_removing_every_does_not_rename_a_job() {
        let without = shop(
            "fundamental::mount_jobs! { Sweep, Lapse }\n\
             #[job]\nasync fn sweep() {}\n\
             #[job(name = \"hold.lapse\")]\nasync fn lapse() {}\n",
            &[],
        );
        let with = shop(
            "fundamental::mount_jobs! { Sweep, Lapse }\n\
             #[job(every = \"1m\")]\nasync fn sweep() {}\n\
             #[job(every = \"1m\", name = \"hold.lapse\")]\nasync fn lapse() {}\n",
            &[],
        );
        assert_eq!(
            lines(&mounted_by_www(&without)),
            lines(&mounted_by_www(&with))
        );
    }

    #[test]
    fn a_declared_function_that_is_not_mounted_is_not_a_mounted_name() {
        let shop = shop(
            "fundamental::mount_jobs! { LapseHold }\n\
             #[job]\nasync fn lapse_hold() {}\n#[job]\nasync fn send_reminder() {}\n",
            &[],
        );
        assert_eq!(lines(&mounted_by_www(&shop)), ["job lapse_hold"]);
    }

    #[test]
    fn retired_names_in_a_list_are_not_markers() {
        let shop = shop(
            "fundamental::mount_jobs! { LapseHold, retired = [\"send_reminder\"] }\n\
             #[job]\nasync fn lapse_hold() {}\n",
            &[],
        );
        let mounted = mounted_by_www(&shop);
        assert_eq!(
            lines(&mounted),
            ["job lapse_hold"],
            "{:?}",
            mounted.unknown()
        );
    }

    #[test]
    fn a_list_in_a_module_of_the_app_is_read() {
        let shop = shop(
            "mod sync {\n    fundamental::mount_slices! { Mine }\n\
             #[slice(Animal)]\n    async fn mine() {}\n}\n",
            &[],
        );
        assert_eq!(lines(&mounted_by_www(&shop)), ["slice mine"]);
    }

    #[test]
    fn a_raw_function_name_is_the_stored_name_without_its_prefix() {
        let shop = shop(
            "fundamental::mount_slices! { Type }\n#[slice(Animal)]\nasync fn r#type() {}\n",
            &[],
        );
        assert_eq!(lines(&mounted_by_www(&shop)), ["slice type"]);
    }

    #[test]
    fn a_marker_is_looked_up_in_the_crate_its_path_starts_with() {
        let shop = shop(
            "fundamental::mount_slices! { domain_shop::slices::Mine, crate::Mine }\n\
             #[slice(Animal, name = \"ours\")]\nasync fn mine() {}\n",
            &[(
                "domain/shop/src/slices.rs",
                "#[slice(Animal)]\nasync fn mine() {}\n",
            )],
        );
        let mounted = mounted_by_www(&shop);
        assert_eq!(
            lines(&mounted),
            ["slice mine", "slice ours"],
            "{:?}",
            mounted.unknown()
        );
    }

    #[test]
    fn a_marker_no_function_declares_is_unknown_with_its_path() {
        let shop = shop(
            "fundamental::mount_jobs! { domain_shop::jobs::LapseHold }\n",
            &[],
        );
        let mounted = mounted_by_www(&shop);
        assert_eq!(
            mounted.unknown(),
            [UnknownMount::NotDeclared {
                kind: StoredNameKind::Job,
                path: "domain_shop::jobs::LapseHold".to_owned(),
                marker: "LapseHold".to_owned(),
            }]
        );
    }

    #[test]
    fn a_marker_no_function_declares_is_not_a_mounted_name() {
        let shop = shop(
            "fundamental::mount_jobs! { domain_shop::jobs::LapseHold }\n",
            &[],
        );
        assert!(mounted_by_www(&shop).names().is_empty());
    }

    #[test]
    fn a_marker_two_crates_declare_under_two_names_is_unknown_without_a_crate_to_look_in() {
        let shop = shop(
            "use domain_shop::slices::Mine;\nfundamental::mount_slices! { Mine }\n",
            &[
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
        let mounted = mounted_by_www(&shop);
        assert_eq!(
            mounted.unknown(),
            [UnknownMount::DeclaredTwice {
                kind: StoredNameKind::Slice,
                path: "Mine".to_owned(),
                marker: "Mine".to_owned(),
                one: "mine".to_owned(),
                other: "theirs".to_owned(),
            }]
        );
    }

    #[test]
    fn a_list_that_is_not_markers_and_retired_names_is_unknown() {
        let shop = shop(
            "fundamental::mount_jobs! { LapseHold, gone = [\"send_reminder\"] }\n\
             #[job]\nasync fn lapse_hold() {}\n",
            &[],
        );
        let mounted = mounted_by_www(&shop);
        assert!(
            matches!(
                mounted.unknown(),
                [UnknownMount::ListNotRead { kind: StoredNameKind::Job, krate, .. }]
                    if krate == "www"
            ),
            "{:?}",
            mounted.unknown()
        );
    }

    #[test]
    fn a_crate_nested_in_the_app_keeps_its_lists_to_itself() {
        let shop = shop(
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
        assert_eq!(lines(&mounted_by_www(&shop)), ["slice mine"]);
    }

    #[test]
    fn the_lists_of_another_app_are_not_read() {
        let shop = shop(
            "fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n",
            &[
                ("apps/api/Cargo.toml", "[package]\nname = \"api\"\n"),
                (
                    "apps/api/src/lib.rs",
                    "fundamental::mount_jobs! { Other }\n#[job]\nasync fn other() {}\n",
                ),
            ],
        );
        assert_eq!(lines(&mounted_by_www(&shop)), ["job lapse_hold"]);
    }

    #[test]
    fn build_output_is_not_read() {
        let shop = shop(
            "fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n",
            &[(
                "apps/www/target/debug/build/out.rs",
                "fundamental::mount_jobs! { Built }\n#[job]\nasync fn built() {}\n",
            )],
        );
        let mounted = mounted_by_www(&shop);
        assert_eq!(
            lines(&mounted),
            ["job lapse_hold"],
            "{:?}",
            mounted.unknown()
        );
    }

    #[test]
    fn a_source_file_that_does_not_parse_is_skipped() {
        let shop = shop(
            "fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n",
            &[("apps/www/src/broken.rs", "fn half(")],
        );
        assert_eq!(lines(&mounted_by_www(&shop)), ["job lapse_hold"]);
    }

    #[test]
    fn an_app_manifest_that_is_not_toml_is_refused() {
        let shop = shop(
            "fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n",
            &[("apps/www/Cargo.toml", "[package\n")],
        );
        let err = MountedNames::of_app(shop.project(), "www").expect_err("not TOML");
        assert!(matches!(err, CliError::TomlSyntax { .. }), "{err:?}");
    }

    #[test]
    fn an_app_whose_manifest_names_no_package_mounts_nothing() {
        let shop = shop(
            "fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n",
            &[("apps/www/Cargo.toml", "[workspace]\n")],
        );
        assert!(mounted_by_www(&shop).names().is_empty());
    }

    #[test]
    fn a_manifest_of_another_crate_that_is_not_toml_does_not_stop_the_reading() {
        let shop = shop(
            "fundamental::mount_jobs! { LapseHold }\n#[job]\nasync fn lapse_hold() {}\n",
            &[("crates/extra/Cargo.toml", "[package\n")],
        );
        assert_eq!(lines(&mounted_by_www(&shop)), ["job lapse_hold"]);
    }
}
