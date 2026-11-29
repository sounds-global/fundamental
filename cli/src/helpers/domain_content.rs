//! [`DomainContent`]: a kind of domain code a domain crate is set up for, chosen with `--with`.

use std::iter::once;

use tracing::{debug, instrument};

use crate::CliError;
use crate::helpers::{DomainCargoFeature, DomainContentHome, DomainDependency, DomainModule};

/// A kind of domain code a domain crate can be set up for. A choice brings its module, its
/// dependencies and its Cargo features together, and a domain holds only what was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum DomainContent {
    /// `models`: the `models` module of `#[derive(Model)]` types.
    Models,
    /// `actions`: the `actions` module of `#[action]` handlers.
    Actions,
    /// `slices`: the `slices` module of syncable models, with the sync features.
    Slices,
    /// `projections`: the `projections` module of `#[projection]` models and their recompute
    /// handlers, with the sync features and the server-side one it is compiled under.
    Projections,
    /// `events`: the `events` module of `#[derive(Message)]` payloads a publisher and a
    /// subscriber share, with the messaging feature it is compiled under.
    Events,
    /// `authz`: the `authz` module of `#[derive(Namespace)]` authorization object types, with
    /// the schema feature it is compiled under.
    Authz,
    /// `messages`: the crate's own localized messages, the source language's MessageFormat 2
    /// file under `locales/`, built by its `build.rs` into the typed messages module `m`, with
    /// `fundamental`'s `messages` feature and the build script's dependency.
    Messages,
}

impl DomainContent {
    /// Every choice, in the order a prompt offers them and a domain crate declares their modules.
    pub(crate) const ALL: [Self; 7] = [
        Self::Models,
        Self::Actions,
        Self::Slices,
        Self::Projections,
        Self::Events,
        Self::Authz,
        Self::Messages,
    ];

    /// The choice's name, as `--with` takes it.
    pub(crate) const fn name(self) -> &'static str {
        match self.home() {
            DomainContentHome::Module(module) => module.name(),
            DomainContentHome::Messages => "messages",
        }
    }

    /// Where its code lives: the module under `src/` it brings, or, for `messages`, the
    /// crate's messages, whose module the build generates (see [`DomainMessages`](crate::helpers::DomainMessages)).
    pub(crate) const fn home(self) -> DomainContentHome {
        match self {
            Self::Models => DomainContentHome::Module(DomainModule::Models),
            Self::Actions => DomainContentHome::Module(DomainModule::Actions),
            Self::Slices => DomainContentHome::Module(DomainModule::Slices),
            Self::Projections => DomainContentHome::Module(DomainModule::Projections),
            Self::Events => DomainContentHome::Module(DomainModule::Events),
            Self::Authz => DomainContentHome::Module(DomainModule::Authz),
            Self::Messages => DomainContentHome::Messages,
        }
    }

    /// The lines the crate root declares its code with, each ending in a newline.
    pub(crate) fn root_lines(self) -> String {
        self.home().root_lines()
    }

    /// The dependencies its module's code needs.
    pub(crate) const fn dependencies(self) -> &'static [DomainDependency] {
        match self {
            Self::Models | Self::Slices | Self::Projections | Self::Events => {
                &[DomainDependency::Fundamental, DomainDependency::Serde]
            }
            Self::Authz => &[DomainDependency::Fundamental],
            Self::Messages => &[
                DomainDependency::FundamentalMessages,
                DomainDependency::MessagesBuild,
            ],
            Self::Actions => &[
                DomainDependency::Fundamental,
                DomainDependency::Serde,
                DomainDependency::FundamentalServerOffWasm,
            ],
        }
    }

    /// The Cargo features its module is built under: none, the features of sync, `events` or
    /// `authz`.
    pub(crate) const fn features(self) -> &'static [DomainCargoFeature] {
        match self {
            // The messages build for every target, the browser's among them.
            Self::Models | Self::Actions | Self::Messages => &[],
            // A slice's server half is built off the browser, so it needs `sync-server` there; a
            // projection is compiled only under `sync-server`, and its rows sync to devices.
            Self::Slices | Self::Projections => &[
                DomainCargoFeature::Sync,
                DomainCargoFeature::Device,
                DomainCargoFeature::SyncServer,
            ],
            // Messaging links NATS, which no browser build can, so the module is behind a feature
            // only a server build asks for.
            Self::Events => &[DomainCargoFeature::Events],
            // The schema types sit behind a feature, so a build that checks no permission, the
            // browser's among them, does not compile the authorization crate.
            Self::Authz => &[DomainCargoFeature::Authz],
        }
    }

    /// The Cargo features a domain crate holding `contents` declares: theirs, and `requested`
    /// (what its apps ask of it), with every feature those imply, each once, in the order
    /// `[features]` lists them.
    ///
    /// `fun new` and every command that sets up an existing domain derive the features here, so
    /// they cannot drift apart.
    pub(crate) fn features_of(
        contents: &[Self],
        requested: impl IntoIterator<Item = DomainCargoFeature>,
    ) -> Vec<DomainCargoFeature> {
        DomainCargoFeature::closure(
            contents
                .iter()
                .flat_map(|content| content.features().iter().copied())
                .chain(requested),
        )
    }

    /// The dependencies a domain crate holding `contents` takes: theirs, and `fundamental` when
    /// it `declares_features`, since every feature forwards one of `fundamental`'s; each once,
    /// in manifest order. `fundamental` with `messages` stands in for a plain `fundamental`, so
    /// the crate lists it once.
    pub(crate) fn dependencies_of(
        contents: &[Self],
        declares_features: bool,
    ) -> Vec<DomainDependency> {
        let mut dependencies: Vec<DomainDependency> = contents
            .iter()
            .flat_map(|content| content.dependencies().iter().copied())
            .chain(declares_features.then_some(DomainDependency::Fundamental))
            .collect();
        dependencies.sort();
        dependencies.dedup();
        if dependencies.contains(&DomainDependency::FundamentalMessages) {
            dependencies.retain(|dependency| *dependency != DomainDependency::Fundamental);
        }
        dependencies
    }

    /// The dependencies and the Cargo features a domain crate holding `contents` takes when
    /// `requested` is asked of it: [`Self::dependencies_of`] for what
    /// [`Self::features_of`] declares, so every caller derives both from one rule.
    pub(crate) fn takes(
        contents: &[Self],
        requested: impl IntoIterator<Item = DomainCargoFeature>,
    ) -> (Vec<DomainDependency>, Vec<DomainCargoFeature>) {
        let features = Self::features_of(contents, requested);
        let dependencies = Self::dependencies_of(contents, !features.is_empty());
        (dependencies, features)
    }

    /// What a prompt shows for the choice.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Models => "models       ·  Persisted types (#[derive(Model)])",
            Self::Actions => "actions      ·  Server calls (#[action])",
            Self::Slices => "slices       ·  Offline-first sync (#[slice])",
            Self::Projections => "projections  ·  Server-kept read models (#[projection])",
            Self::Events => {
                "events       ·  Messages a publisher and a subscriber share (#[derive(Message)])"
            }
            Self::Authz => "authz        ·  Authorization object types (#[derive(Namespace)])",
            Self::Messages => {
                "messages     ·  Localized messages (MessageFormat 2, typed by the build)"
            }
        }
    }

    /// The choices `--with` names, each once, in the order of [`Self::ALL`]; `none` and an empty
    /// item name nothing.
    ///
    /// # Errors
    /// [`CliError::UnknownDomainContent`] for a name that is no choice, with the valid names.
    #[instrument(err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    pub(crate) fn parse_list(values: &[String]) -> Result<Vec<Self>, CliError> {
        let mut chosen = Vec::new();
        for value in values {
            let name = value.trim().to_ascii_lowercase();
            if name.is_empty() || name == "none" {
                debug!(value, "a --with item that names no choice");
                continue;
            }
            let Some(content) = Self::ALL.into_iter().find(|c| c.name() == name) else {
                return Err(CliError::UnknownDomainContent {
                    value: value.clone(),
                    valid: Self::valid_names(),
                });
            };
            if !chosen.contains(&content) {
                chosen.push(content);
            }
        }
        chosen.sort();
        Ok(chosen)
    }

    /// The names `--with` takes, as an error lists them: `none, models, actions, slices, …`.
    fn valid_names() -> String {
        once("none")
            .chain(Self::ALL.iter().map(|c| c.name()))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;
    use crate::helpers::logged;

    fn parsed(values: &[&str]) -> Result<Vec<DomainContent>, CliError> {
        let values: Vec<String> = values.iter().map(|v| (*v).to_owned()).collect();
        DomainContent::parse_list(&values)
    }

    #[test]
    fn each_name_is_its_choice() {
        assert_eq!(
            parsed(&[
                "models",
                "actions",
                "slices",
                "projections",
                "events",
                "authz",
                "messages"
            ])
            .unwrap(),
            DomainContent::ALL
        );
    }

    #[test]
    fn none_chooses_nothing() {
        assert_eq!(parsed(&["none"]).unwrap(), []);
    }

    #[test]
    fn the_choices_keep_the_order_of_the_crate_whatever_the_order_named() {
        assert_eq!(
            parsed(&["slices", "models"]).unwrap(),
            [DomainContent::Models, DomainContent::Slices]
        );
    }

    #[test]
    fn a_choice_named_twice_is_taken_once() {
        assert_eq!(
            parsed(&["models", " Models "]).unwrap(),
            [DomainContent::Models]
        );
    }

    #[test]
    fn an_unknown_name_is_refused_with_the_valid_names() {
        let error = parsed(&["models", "modles"]).expect_err("a typo");
        assert!(
            matches!(&error, CliError::UnknownDomainContent { value, valid }
                if value == "modles" && valid == "none, models, actions, slices, projections, events, authz, messages"),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "CLI_090");
        assert_eq!(error.http_status_code(), 400);
    }

    #[test]
    fn only_actions_build_off_wasm_with_the_server() {
        for content in DomainContent::ALL {
            let off_wasm = content
                .dependencies()
                .contains(&DomainDependency::FundamentalServerOffWasm);
            assert_eq!(off_wasm, content == DomainContent::Actions, "{content:?}");
        }
    }

    #[test]
    fn no_contents_and_no_request_declare_no_feature() {
        assert!(DomainContent::features_of(&[], []).is_empty());
    }

    #[test]
    fn the_features_of_slices_are_the_sync_features_with_what_they_imply() {
        use DomainCargoFeature::{Device, Sync, SyncServer};
        assert_eq!(
            DomainContent::features_of(&[DomainContent::Slices], []),
            [Sync, Device, SyncServer]
        );
    }

    #[test]
    fn a_requested_feature_joins_the_contents_features_with_what_it_implies() {
        use DomainCargoFeature::{Server, Sync, SyncServer};
        assert_eq!(
            DomainContent::features_of(&[DomainContent::Models], [SyncServer, Server]),
            [Server, Sync, SyncServer]
        );
    }

    #[test]
    fn no_contents_and_no_feature_take_no_dependency() {
        assert!(DomainContent::dependencies_of(&[], false).is_empty());
    }

    #[test]
    fn a_crate_that_declares_features_takes_fundamental_even_with_no_contents() {
        assert_eq!(
            DomainContent::dependencies_of(&[], true),
            [DomainDependency::Fundamental]
        );
    }

    #[test]
    fn the_dependencies_of_several_contents_are_each_listed_once_in_manifest_order() {
        use DomainDependency::{
            FundamentalMessages, FundamentalServerOffWasm, MessagesBuild, Serde,
        };
        assert_eq!(
            DomainContent::dependencies_of(&DomainContent::ALL, true),
            [
                FundamentalMessages,
                Serde,
                FundamentalServerOffWasm,
                MessagesBuild
            ]
        );
    }

    #[test]
    fn parsing_is_logged_in_a_span_with_the_values() {
        let (_parsed, logs) = logged(|| parsed(&["none"]));
        assert!(logs.contains("parse_list{"), "{logs}");
        assert!(
            logs.contains("a --with item that names no choice"),
            "{logs}"
        );
    }

    #[test]
    fn only_slices_projections_events_and_authz_bring_cargo_features() {
        assert!(DomainContent::Models.features().is_empty());
        assert!(DomainContent::Actions.features().is_empty());
        assert!(!DomainContent::Slices.features().is_empty());
        assert!(!DomainContent::Projections.features().is_empty());
        assert!(!DomainContent::Events.features().is_empty());
        assert!(!DomainContent::Authz.features().is_empty());
    }

    #[test]
    fn the_features_of_authz_are_the_one_their_module_is_built_under() {
        assert_eq!(
            DomainContent::features_of(&[DomainContent::Authz], []),
            [DomainCargoFeature::Authz]
        );
        assert_eq!(DomainModule::Authz.gate(), Some(DomainCargoFeature::Authz));
    }

    #[test]
    fn messages_take_fundamental_once_with_messages_and_the_build_script_s_dependency() {
        use DomainDependency::{FundamentalMessages, MessagesBuild, Serde};
        assert_eq!(
            DomainContent::dependencies_of(&[DomainContent::Models, DomainContent::Messages], true),
            [FundamentalMessages, Serde, MessagesBuild]
        );
    }

    #[test]
    fn messages_bring_no_cargo_feature_so_they_build_for_every_target() {
        assert!(DomainContent::features_of(&[DomainContent::Messages], []).is_empty());
    }

    #[test]
    fn messages_are_declared_by_the_messages_macro_in_the_crate_root() {
        assert_eq!(
            DomainContent::Messages.root_lines(),
            "fundamental::messages::messages!();\n"
        );
    }

    #[test]
    fn the_features_of_events_are_the_one_their_module_is_built_under() {
        assert_eq!(
            DomainContent::features_of(&[DomainContent::Events], []),
            [DomainCargoFeature::Events]
        );
    }

    #[test]
    fn the_features_of_projections_include_the_sync_server_their_module_is_built_under() {
        use DomainCargoFeature::{Device, Sync, SyncServer};
        assert_eq!(
            DomainContent::features_of(&[DomainContent::Projections], []),
            [Sync, Device, SyncServer]
        );
        assert_eq!(DomainModule::Projections.gate(), Some(SyncServer));
    }
}
