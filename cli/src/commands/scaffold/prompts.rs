//! Interactive prompts for scaffolding; [`PlanResolver`](super::PlanResolver) decides when each runs.

use dialoguer::{Confirm, Input, MultiSelect, Select};
use fundamental::Validate;
use tracing::{debug, instrument};

use super::project_name::ProjectName;
use super::project_plan::DEFAULT_APP;
use crate::engine::Engine;
use crate::helpers::{DomainContent, DomainEntry, DomainListing, DomainName};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext, Surface};

pub(crate) struct ScaffoldPrompts(CommandContext);

impl ScaffoldPrompts {
    pub(crate) fn new(ctx: CommandContext) -> Self {
        Self(ctx)
    }

    pub(crate) fn ui(&self) -> &Ui {
        self.0.ui()
    }

    pub(crate) fn intro(&self) {
        let ui = self.0.ui();
        ui.blank();
        ui.wordmark();
        ui.detail("One codebase. Every surface.");
        ui.blank();
    }

    /// Prompt for the project name until it is a valid crate name.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run.
    pub(crate) fn project_name(&self) -> CliResult<String> {
        Input::with_theme(&Ui::prompt_theme())
            .with_prompt("Project name")
            .validate_with(|input: &String| -> Result<(), String> {
                ProjectName::new(input.as_str())
                    .validate()
                    .map_err(|e| e.to_string())
            })
            .interact_text()
            .map_err(CliError::prompt_failed)
    }

    /// Prompt for the domain's name, offering `default`, until it is a valid crate name.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run, or [`CliError::Validation`]
    /// if the answer the prompt accepted is not a domain name after all.
    #[instrument(skip(self), fields(default = default.as_str()))]
    pub(crate) fn domain_name(&self, default: &DomainName) -> CliResult<DomainName> {
        answered_domain_name(default, ask_domain_name)
    }

    /// Multi-select of the surfaces; none yields a domain-only library project.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run, or answers with a position
    /// outside its choices.
    #[instrument(skip_all)]
    pub(crate) fn surfaces(&self) -> CliResult<Vec<Surface>> {
        let labels = choice_labels(&SURFACE_CHOICES);

        let selected = MultiSelect::with_theme(&Ui::prompt_theme())
            .with_prompt("Which surfaces does your app target? (space to toggle, enter to confirm)")
            .items(&labels)
            .defaults(&vec![false; labels.len()])
            .interact()
            .map_err(CliError::prompt_failed)?;

        ticked_values("surfaces multi-select", &SURFACE_CHOICES, selected)
    }

    /// Multi-select of what the domain is set up for, none ticked; none yields a bare crate.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run, or answers with a position
    /// outside its choices.
    #[instrument(skip_all)]
    pub(crate) fn domain_contents(&self) -> CliResult<Vec<DomainContent>> {
        let labels: Vec<&str> = DomainContent::ALL.iter().map(|c| c.label()).collect();
        let ticked = MultiSelect::with_theme(&Ui::prompt_theme())
            .with_prompt(
                "What does the domain hold? (space to toggle, enter to confirm — none is fine)",
            )
            .items(&labels)
            .defaults(&vec![false; labels.len()])
            .interact()
            .map_err(CliError::prompt_failed)?;
        let contents = ticked_choices("contents multi-select", &DomainContent::ALL, ticked)?;
        Ok(contents.into_iter().copied().collect())
    }

    /// Prompt for the app name, defaulting to [`DEFAULT_APP`].
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run.
    pub(crate) fn app_name(&self) -> CliResult<String> {
        Input::with_theme(&Ui::prompt_theme())
            .with_prompt("App name")
            .default(DEFAULT_APP.to_string())
            .validate_with(|input: &String| -> Result<(), String> {
                ProjectName::new(input.as_str())
                    .validate()
                    .map_err(|e| e.to_string())
            })
            .interact_text()
            .map_err(CliError::prompt_failed)
    }

    /// Prompt for the database engines: none, one, or several.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run, or answers with a position
    /// outside its choices.
    #[instrument(skip_all)]
    pub(crate) fn databases(&self) -> CliResult<Vec<Engine>> {
        let labels = choice_labels(&DATABASE_CHOICES);

        let selected = MultiSelect::with_theme(&Ui::prompt_theme())
            .with_prompt("Databases? (space to toggle, enter to confirm — none is fine)")
            .items(&labels)
            .defaults(&vec![false; labels.len()])
            .interact()
            .map_err(CliError::prompt_failed)?;

        ticked_values("databases multi-select", &DATABASE_CHOICES, selected)
    }

    /// Select the backend a slice model targets among `engines`, by directory name, the first
    /// offered, returning the one chosen.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run, or answers with a position
    /// outside `engines`.
    #[instrument(skip_all, fields(engines = engines.len()))]
    pub(crate) fn slice_engine(&self, engines: &[Engine]) -> CliResult<Engine> {
        let labels: Vec<&str> = engines.iter().map(Engine::dir_name).collect();
        let index = Select::with_theme(&Ui::prompt_theme())
            .with_prompt("Which database should the slice model target?")
            .items(&labels)
            .default(0)
            .interact()
            .map_err(CliError::prompt_failed)?;
        selected_engine(engines, index)
    }

    /// Select one of the project's domains by name, returning the one chosen.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run, or answers with a position
    /// outside the listing.
    #[instrument(skip_all, fields(domains = crates.len()))]
    pub(crate) fn domain<'c>(&self, crates: &'c DomainListing) -> CliResult<&'c DomainEntry> {
        let names: Vec<&str> = crates.names().collect();
        let index = Select::with_theme(&Ui::prompt_theme())
            .with_prompt("Which domain?")
            .items(&names)
            .default(0)
            .interact()
            .map_err(CliError::prompt_failed)?;
        selected_domain(crates, index)
    }

    /// Multi-select of the project's domains by name, none ticked, returning those chosen.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run, or answers with a position
    /// outside the listing.
    #[instrument(skip_all, fields(domains = crates.len()))]
    pub(crate) fn domains<'c>(&self, crates: &'c DomainListing) -> CliResult<Vec<&'c DomainEntry>> {
        let names: Vec<&str> = crates.names().collect();
        let ticked = MultiSelect::with_theme(&Ui::prompt_theme())
            .with_prompt("Which domains does the app use? (space to toggle, enter to confirm)")
            .items(&names)
            .defaults(&vec![false; names.len()])
            .interact()
            .map_err(CliError::prompt_failed)?;
        ticked
            .into_iter()
            .map(|index| selected_domain(crates, index))
            .collect()
    }

    /// Multi-select of `apps` that use a new domain, none ticked, returning those ticked.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run, or answers with a position
    /// outside `apps`.
    #[instrument(skip_all, fields(apps = apps.len()))]
    pub(crate) fn apps(&self, apps: &[String]) -> CliResult<Vec<String>> {
        ticked_apps(
            "Which apps use the domain? (space to toggle, enter to confirm — none is fine)",
            apps,
        )
    }

    /// Multi-select of `apps` that serve a new `item` (`action`, `slice`), none ticked,
    /// returning those ticked.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run, or answers with a position
    /// outside `apps`.
    #[instrument(skip_all, fields(item, apps = apps.len()))]
    pub(crate) fn serving_apps(&self, item: &str, apps: &[String]) -> CliResult<Vec<String>> {
        ticked_apps(
            &format!(
                "Which apps serve the new {item}? Each gains it in its mount list (space to toggle, enter to confirm — none is fine)"
            ),
            apps,
        )
    }

    /// Ask whether to set up Tailwind CSS for the web surface.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run.
    pub(crate) fn tailwind(&self) -> CliResult<bool> {
        Confirm::with_theme(&Ui::prompt_theme())
            .with_prompt("Set up Tailwind CSS for the web surface?")
            .default(false)
            .interact()
            .map_err(CliError::prompt_failed)
    }

    /// Confirm the plan before anything is written; `subject` is `"project"` or `"app"`.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the terminal prompt cannot run.
    pub(crate) fn confirm(&self, subject: &str) -> CliResult<bool> {
        Confirm::with_theme(&Ui::prompt_theme())
            .with_prompt(format!("Create this {subject}?"))
            .default(true)
            .interact()
            .map_err(CliError::prompt_failed)
    }
}

/// The domain name `ask` answers when offered `default`.
///
/// # Errors
/// What `ask` returns, or [`CliError::Validation`] if its answer is not a domain name.
#[instrument(skip_all, fields(default = default.as_str()))]
fn answered_domain_name(
    default: &DomainName,
    ask: impl FnOnce(&DomainName) -> CliResult<String>,
) -> CliResult<DomainName> {
    DomainName::parse(&ask(default)?)
}

/// The answer to the domain-name prompt, which asks again until it is a valid crate name.
#[instrument(skip_all, fields(default = default.as_str()))]
fn ask_domain_name(default: &DomainName) -> CliResult<String> {
    Input::with_theme(&Ui::prompt_theme())
        .with_prompt("Domain name")
        .default(default.as_str().to_owned())
        .validate_with(|input: &String| domain_name_answer(input))
        .interact_text()
        .map_err(CliError::prompt_failed)
}

/// Whether the prompt takes `input` as the domain's name, or asks again with what it broke,
/// logging the refusal.
fn domain_name_answer(input: &str) -> Result<(), String> {
    DomainName::parse(input).map(|_| ()).map_err(|error| {
        debug!(answer = input, %error, "domain name refused, asking again");
        error.to_string()
    })
}

/// Multi-select of `apps` under `prompt`, none ticked, returning those ticked.
///
/// # Errors
/// [`CliError::PromptFailed`] if the terminal prompt cannot run, or answers with a position
/// outside `apps`.
fn ticked_apps(prompt: &str, apps: &[String]) -> CliResult<Vec<String>> {
    let ticked = MultiSelect::with_theme(&Ui::prompt_theme())
        .with_prompt(prompt)
        .items(apps)
        .defaults(&vec![false; apps.len()])
        .interact()
        .map_err(CliError::prompt_failed)?;
    let ticked = ticked_choices("apps multi-select", apps, ticked)?;
    Ok(ticked.into_iter().cloned().collect())
}

/// The surfaces the surfaces multi-select offers, in order, each with its label.
const SURFACE_CHOICES: [(Surface, &str); 6] = [
    (Surface::Worker, "Worker  ·  NATS consumer"),
    (Surface::Socket, "Socket  ·  WebSocket server"),
    (Surface::Api, "API     ·  HTTP API server"),
    (
        Surface::Web,
        "Web     ·  Server-rendered pages (SSR + islands)",
    ),
    (
        Surface::Sync,
        "Sync    ·  Slice-sync server (offline-first replication)",
    ),
    (
        Surface::Native,
        "Native  ·  Desktop + mobile app (Tauri, pages in-process)",
    ),
];

/// The engines the databases multi-select offers, in order, each with its label.
const DATABASE_CHOICES: [(Engine, &str); 3] = [
    (Engine::SqlDb, "SqlDb   ·  PostgreSQL-compatible SQL"),
    (Engine::CqlDb, "CqlDb   ·  Cassandra CQL"),
    (Engine::TypeDb, "TypeDb  ·  TypeDB graph (TypeQL)"),
];

/// The labels of a `(value, label)` choice table, in order, as its multi-select lists them.
fn choice_labels<T>(choices: &[(T, &'static str)]) -> Vec<&'static str> {
    choices.iter().map(|(_, label)| *label).collect()
}

/// The values of a `(value, label)` choice table at the positions the multi-select named
/// `select` answered with, in that order.
///
/// # Errors
/// [`CliError::PromptFailed`] for the first position outside `choices`.
fn ticked_values<T: Clone>(
    select: &str,
    choices: &[(T, &str)],
    positions: impl IntoIterator<Item = usize>,
) -> CliResult<Vec<T>> {
    let ticked = ticked_choices(select, choices, positions)?;
    Ok(ticked.into_iter().map(|(value, _)| value.clone()).collect())
}

/// The choices at the positions the multi-select named `select` answered with, in that order.
///
/// # Errors
/// [`CliError::PromptFailed`] for the first position outside `choices`.
fn ticked_choices<'c, T>(
    select: &str,
    choices: &'c [T],
    positions: impl IntoIterator<Item = usize>,
) -> CliResult<Vec<&'c T>> {
    positions
        .into_iter()
        .map(|index| {
            choices
                .get(index)
                .ok_or_else(|| CliError::answer_outside_choices(select, index, choices.len()))
        })
        .collect()
}

/// The entry of `crates` at the position the domain select answered with.
///
/// # Errors
/// [`CliError::PromptFailed`] for a position outside the listing.
#[instrument(level = "debug", skip(crates), fields(domains = crates.len()))]
fn selected_domain(crates: &DomainListing, index: usize) -> CliResult<&DomainEntry> {
    crates
        .get(index)
        .ok_or_else(|| CliError::answer_outside_choices("domain select", index, crates.len()))
}

/// The engine of `engines` at the position the engine select answered with.
///
/// # Errors
/// [`CliError::PromptFailed`] for a position outside `engines`.
#[instrument(level = "debug", skip(engines), fields(engines = engines.len()))]
fn selected_engine(engines: &[Engine], index: usize) -> CliResult<Engine> {
    engines
        .get(index)
        .cloned()
        .ok_or_else(|| CliError::answer_outside_choices("engine select", index, engines.len()))
}

#[cfg(test)]
mod tests {
    use fundamental::core::Error as _;

    use super::*;
    use crate::helpers::{DomainsProject, assert_span, logged};

    fn acme() -> DomainName {
        DomainName::parse("acme").expect("a valid domain name")
    }

    #[test]
    fn the_prompt_takes_a_crate_name() {
        assert_eq!(domain_name_answer("shop"), Ok(()));
    }

    #[test]
    fn the_prompt_asks_again_with_the_rule_a_name_broke() {
        let refused = domain_name_answer("1bad").expect_err("an invalid domain name");
        assert!(
            refused.contains("name must start with a letter or underscore"),
            "{refused}"
        );
    }

    #[test]
    fn a_refused_answer_is_logged_with_the_rule_it_broke() {
        let (_refused, logs) = logged(|| domain_name_answer("1bad"));
        assert!(
            logs.contains("DEBUG")
                && logs.contains("domain name refused, asking again")
                && logs.contains("answer=\"1bad\"")
                && logs.contains("name must start with a letter or underscore"),
            "{logs}"
        );
    }

    #[test]
    fn an_accepted_answer_logs_no_refusal() {
        let (_accepted, logs) = logged(|| domain_name_answer("shop"));
        assert!(!logs.contains("domain name refused"), "{logs}");
    }

    #[test]
    fn the_prompt_asks_again_for_an_empty_name() {
        let refused = domain_name_answer("").expect_err("an empty domain name");
        assert!(refused.contains("name cannot be empty"), "{refused}");
    }

    #[test]
    fn the_prompt_is_offered_the_default() {
        let mut offered = None;
        answered_domain_name(&acme(), |default| {
            offered = Some(default.clone());
            Ok("shop".to_owned())
        })
        .expect("a valid answer");
        assert_eq!(offered, Some(acme()));
    }

    #[test]
    fn the_answer_to_the_prompt_is_the_domain_name() {
        let domain = answered_domain_name(&acme(), |_default| Ok("shop".to_owned()));
        assert_eq!(domain.expect("a valid answer").as_str(), "shop");
    }

    #[test]
    fn an_answer_with_hyphens_is_spelled_with_underscores() {
        let domain = answered_domain_name(&acme(), |_default| Ok("my-shop".to_owned()));
        assert_eq!(domain.expect("a valid answer").as_str(), "my_shop");
    }

    #[test]
    fn an_answer_that_is_no_domain_name_is_a_validation_failure() {
        let error = answered_domain_name(&acme(), |_default| Ok("1bad".to_owned()))
            .expect_err("an invalid answer");
        assert!(matches!(error, CliError::Validation(_)), "{error:?}");
        assert_eq!(error.error_code(), "CLI_004");
    }

    #[test]
    fn answering_the_prompt_is_a_span_naming_the_default() {
        let (_domain, logs) = logged(|| answered_domain_name(&acme(), |_| Ok("shop".to_owned())));
        assert_span(&logs, "answered_domain_name", &[("default", "\"acme\"")]);
    }

    #[test]
    fn a_prompt_that_cannot_run_is_a_prompt_failure() {
        let error = answered_domain_name(&acme(), |_default| {
            Err(CliError::PromptFailed {
                reason: "prompt failed: not a terminal".to_owned(),
                source: None,
            })
        })
        .expect_err("no prompt");
        assert!(matches!(error, CliError::PromptFailed { .. }), "{error:?}");
        assert_eq!(error.error_code(), "CLI_003");
    }

    /// The listing of a project with one crate under `domain/` for each name.
    fn listing(names: &[&str]) -> DomainListing {
        DomainsProject::new(names).project().domain_crates()
    }

    #[test]
    fn the_select_answers_the_domain_at_its_position_in_name_order() {
        let crates = listing(&["shared", "billing"]);
        assert_eq!(selected_domain(&crates, 1).unwrap().name(), "shared");
    }

    #[test]
    fn a_position_outside_the_listing_is_a_prompt_failure() {
        let crates = listing(&["billing", "shared"]);
        let err = selected_domain(&crates, 2).unwrap_err();
        assert!(
            matches!(&err, CliError::PromptFailed { reason, source: None } if reason.contains("answered 2, outside its 2 choices"))
        );
        assert_eq!(err.error_code(), "CLI_003");
    }

    #[test]
    fn any_position_in_an_empty_listing_is_a_prompt_failure() {
        let crates = listing(&[]);
        let err = selected_domain(&crates, 0).unwrap_err();
        assert!(matches!(err, CliError::PromptFailed { .. }));
    }

    #[test]
    fn a_domain_select_outside_the_listing_is_a_span_counting_the_domains() {
        let crates = listing(&["billing", "shared"]);
        let (selected, logs) = logged(|| selected_domain(&crates, 2).err());
        let err = selected.expect("a position outside the listing fails");
        assert!(matches!(err, CliError::PromptFailed { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_003");
        assert_span(
            &logs,
            "selected_domain",
            &[("index", "2"), ("domains", "2")],
        );
    }

    #[test]
    fn the_engine_select_answers_the_engine_at_its_position() {
        let engines = [Engine::SqlDb, Engine::CqlDb];
        assert_eq!(selected_engine(&engines, 1).unwrap(), Engine::CqlDb);
    }

    #[test]
    fn an_engine_position_outside_the_choices_is_a_prompt_failure() {
        let err = selected_engine(&[Engine::SqlDb, Engine::CqlDb], 2).unwrap_err();
        assert!(
            matches!(&err, CliError::PromptFailed { reason, source: None } if reason.contains("answered 2, outside its 2 choices")),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_003");
    }

    #[test]
    fn an_engine_select_outside_the_choices_is_a_span_counting_the_engines() {
        let (selected, logs) = logged(|| selected_engine(&[Engine::SqlDb, Engine::CqlDb], 2));
        let err = selected.expect_err("a position outside the choices fails");
        assert!(matches!(err, CliError::PromptFailed { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_003");
        assert_span(
            &logs,
            "selected_engine",
            &[("index", "2"), ("engines", "2")],
        );
    }

    #[test]
    fn the_surfaces_multi_select_answers_the_surfaces_at_its_positions() {
        let surfaces = ticked_values("surfaces multi-select", &SURFACE_CHOICES, [0, 2]).unwrap();
        assert_eq!(surfaces, [Surface::Worker, Surface::Api]);
    }

    #[test]
    fn a_surfaces_position_outside_the_choices_is_a_prompt_failure() {
        let err = ticked_values("surfaces multi-select", &SURFACE_CHOICES, [1, 6]).unwrap_err();
        assert!(
            matches!(&err, CliError::PromptFailed { reason, source: None } if reason == "the surfaces multi-select answered 6, outside its 6 choices"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_003");
    }

    #[test]
    fn the_databases_multi_select_answers_the_engines_at_its_positions() {
        let engines = ticked_values("databases multi-select", &DATABASE_CHOICES, [1]).unwrap();
        assert_eq!(engines, [Engine::CqlDb]);
    }

    #[test]
    fn the_databases_multi_select_offers_typedb_beside_the_table_engines() {
        let labels = choice_labels(&DATABASE_CHOICES);
        assert!(labels[2].starts_with("TypeDb"), "{labels:?}");
        let engines = ticked_values("databases multi-select", &DATABASE_CHOICES, [0, 2]).unwrap();
        assert_eq!(engines, [Engine::SqlDb, Engine::TypeDb]);
    }

    #[test]
    fn a_databases_position_outside_the_choices_is_a_prompt_failure() {
        let err = ticked_values("databases multi-select", &DATABASE_CHOICES, [3]).unwrap_err();
        assert!(
            matches!(&err, CliError::PromptFailed { reason, source: None } if reason == "the databases multi-select answered 3, outside its 3 choices"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_003");
    }

    #[test]
    fn no_ticked_database_is_no_engine() {
        assert_eq!(
            ticked_values("databases multi-select", &DATABASE_CHOICES, []).unwrap(),
            []
        );
    }
}
