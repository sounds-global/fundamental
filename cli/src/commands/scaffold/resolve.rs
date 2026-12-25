//! [`PlanResolver`]: each scaffold choice from its flag, else a prompt when attended, else a default.

use std::convert::Infallible;
use std::fmt::Debug;

use super::ScaffoldPrompts;
use super::project_name::ProjectName;
use super::project_plan::DEFAULT_APP;
use crate::engine::Engine;
use crate::helpers::{
    AppDomains, DomainContent, DomainCrate, DomainEntry, DomainListing, DomainName, Manifest,
    Project, ServingApps,
};
use crate::{CliError, CliResult, Surface};
use console::user_attended;
use fundamental::Validate;
use tracing::field::Empty;
use tracing::{Span, debug, instrument};

pub(crate) struct PlanResolver<'a> {
    prompts: &'a ScaffoldPrompts,
    /// Attended, and not forced non-interactive.
    interactive: bool,
}

impl<'a> PlanResolver<'a> {
    /// The resolver a scaffolding command resolves every choice through, asking with `prompts`:
    /// it may prompt and confirm when a person attends the run and `--yes` was not given.
    ///
    /// Every scaffolding command builds its resolver here, once, so whether a run may ask is
    /// decided in one place and logged once at debug with `attended`, `yes` and `interactive`.
    /// A command without `--yes` (`fun add surface`, every generator) builds its resolver with
    /// [`Self::for_run_without_yes`] instead. The spans of every resolution carry the decision as
    /// `interactive`; [`Self::interactive`] answers it for the command's own confirmation.
    pub(crate) fn for_run(prompts: &'a ScaffoldPrompts, yes: bool) -> Self {
        Self::deciding(prompts, user_attended(), yes)
    }

    /// The resolver [`Self::for_run`] builds for a command that has no `--yes` flag: it may
    /// prompt and confirm whenever a person attends the run.
    pub(crate) fn for_run_without_yes(prompts: &'a ScaffoldPrompts) -> Self {
        Self::for_run(prompts, false)
    }

    /// A resolver that may ask exactly as given, for a test that drives one branch.
    #[cfg(test)]
    pub(crate) const fn new(prompts: &'a ScaffoldPrompts, interactive: bool) -> Self {
        Self {
            prompts,
            interactive,
        }
    }

    /// Whether this run may prompt and confirm: attended, and `--yes` not given.
    pub(crate) const fn interactive(&self) -> bool {
        self.interactive
    }

    /// The resolver for a run `attended` or not, with `--yes` given or not, logging the decision.
    fn deciding(prompts: &'a ScaffoldPrompts, attended: bool, yes: bool) -> Self {
        let interactive = !yes && attended;
        debug!(
            attended,
            yes, interactive, "decided whether the run may prompt and confirm"
        );
        Self {
            prompts,
            interactive,
        }
    }

    /// The project name from the validated flag or a prompt.
    ///
    /// # Errors
    /// [`CliError::Validation`], [`CliError::MissingProjectName`] when non-interactive, or
    /// [`CliError::PromptFailed`].
    #[instrument(skip(self), fields(interactive = self.interactive))]
    pub(crate) fn name(&self, flag: Option<&str>) -> CliResult<String> {
        self.resolve(
            "the project name",
            flag.map(validated_name),
            Some(|| self.prompts.project_name()),
            || Err(CliError::MissingProjectName),
        )
    }

    /// The domain's name from the flag, else what [`Self::domain_or_ask`] answers, with its
    /// source logged.
    ///
    /// # Errors
    /// [`CliError::Validation`] for a name that cannot name a crate, or [`CliError::PromptFailed`].
    #[instrument(skip(self), fields(interactive = self.interactive))]
    pub(crate) fn domain(&self, flag: Option<&str>, project: &str) -> CliResult<DomainName> {
        self.domain_or_ask(flag, project, |default| self.prompts.domain_name(default))
    }

    /// The domain's name [`Self::domain`] resolves, with the prompt given as `ask`: the flag,
    /// else what `ask` answers when offered the default in an attended run, else the default
    /// itself, the project's name.
    ///
    /// # Errors
    /// [`CliError::Validation`] for a flag, or a project's name, that cannot name a domain (the
    /// project's name is refused before asking), or what `ask` returns.
    #[instrument(skip(self, ask), fields(interactive = self.interactive))]
    fn domain_or_ask(
        &self,
        flag: Option<&str>,
        project: &str,
        ask: impl FnOnce(&DomainName) -> CliResult<DomainName>,
    ) -> CliResult<DomainName> {
        let default = || DomainName::parse(project);
        self.resolve(
            "the domain name",
            flag.map(DomainName::parse),
            Some(|| ask(&default()?)),
            default,
        )
    }

    /// What the domain is set up for: the flag, else a multi-select when attended, else none.
    ///
    /// # Errors
    /// [`CliError::UnknownDomainContent`] for a name in the flag that is no choice, or
    /// [`CliError::PromptFailed`].
    #[instrument(skip(self), fields(interactive = self.interactive))]
    pub(crate) fn domain_contents(&self, flag: Option<&[String]>) -> CliResult<Vec<DomainContent>> {
        self.contents_or_ask(flag, || self.prompts.domain_contents())
    }

    /// The contents [`Self::domain_contents`] resolves, with the multi-select given as `ask`;
    /// where they came from is logged.
    ///
    /// # Errors
    /// [`CliError::UnknownDomainContent`] for a name in the flag that is no choice, or what
    /// `ask` returns.
    fn contents_or_ask(
        &self,
        flag: Option<&[String]>,
        ask: impl FnOnce() -> CliResult<Vec<DomainContent>>,
    ) -> CliResult<Vec<DomainContent>> {
        self.resolve(
            "the domain's contents",
            flag.map(DomainContent::parse_list),
            Some(ask),
            || Ok(Vec::new()),
        )
    }

    /// The surfaces from the flag, a prompt, or none.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the prompt cannot run.
    #[instrument(skip(self), fields(interactive = self.interactive))]
    pub(crate) fn surfaces(&self, flag: Option<&[Surface]>) -> CliResult<Vec<Surface>> {
        self.resolve(
            "the surfaces",
            flag.map(|surfaces| Ok(surfaces.to_vec())),
            Some(|| self.prompts.surfaces()),
            || Ok(Vec::new()),
        )
    }

    /// The app name, once a surface is selected.
    ///
    /// # Errors
    /// [`CliError::Validation`] or [`CliError::PromptFailed`].
    #[instrument(skip(self), fields(interactive = self.interactive))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    pub(crate) fn app(&self, flag: Option<&str>, surfaces: &[Surface]) -> CliResult<String> {
        if surfaces.is_empty() {
            debug!(
                app = DEFAULT_APP,
                "no surface: the app takes the default name"
            );
            return Ok(DEFAULT_APP.to_string());
        }
        self.resolve(
            "the app name",
            flag.map(validated_name),
            Some(|| self.prompts.app_name()),
            || Ok(DEFAULT_APP.to_string()),
        )
    }

    /// The socket port from the flag or `default`; unprompted, and inert without a socket.
    pub(crate) fn port(&self, flag: Option<u16>, surfaces: &[Surface], default: u16) -> u16 {
        if !surfaces.contains(&Surface::Socket) {
            debug!(port = default, "no socket surface: the port is inert");
            return default;
        }
        // The port has no prompt and cannot fail, so the shared step runs with no `ask` and an
        // `Infallible` error, which the irrefutable `Ok` pattern unwraps.
        let Ok(port) = self.resolve::<_, Infallible>(
            "the socket port",
            flag.map(Ok),
            None::<fn() -> Result<u16, Infallible>>,
            || Ok(default),
        );
        port
    }

    /// The database engines; a `sync` surface with no table engine among them gets YSQL for its
    /// slice store, which TypeDB cannot be.
    ///
    /// # Errors
    /// [`CliError::InvalidDatabase`] or [`CliError::PromptFailed`].
    #[instrument(skip(self), fields(interactive = self.interactive))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    pub(crate) fn databases(
        &self,
        flag: Option<&[String]>,
        surfaces: &[Surface],
    ) -> CliResult<Vec<Engine>> {
        if surfaces.is_empty() {
            debug!(surfaces = ?surfaces, "no surface: no database");
            return Ok(Vec::new());
        }
        let engines = self.resolve(
            "the databases",
            flag.map(parse_dbs),
            Some(|| self.prompts.databases()),
            || Ok(Vec::new()),
        )?;
        Ok(with_sync_store(engines, surfaces))
    }

    /// The backend a slice model targets: `--db`, read by [`Engine::parse_slice_flag`], else the
    /// one table engine the project's `fun.toml` wires, else YSQL when it wires none, with a note,
    /// else a select among several when attended. `fun.toml` is read only when `--db` is absent,
    /// and a TypeDB database it wires is left out: it stores no slice.
    ///
    /// # Errors
    /// [`CliError::InvalidDatabase`] for a `--db` that names no backend,
    /// [`CliError::NoSliceStore`] for `--db typeql`,
    /// [`CliError::AmbiguousDatabase`] for several databases in an unattended run, the error
    /// `fun.toml` could not be read with, or [`CliError::PromptFailed`].
    #[instrument(skip_all, fields(db = flag, interactive = self.interactive))]
    pub(crate) fn slice_engine(&self, flag: Option<&str>, project: &Project) -> CliResult<Engine> {
        self.engine_or_ask(
            flag,
            || {
                let wired = Manifest::load(&project.manifest_path())?.database_engines();
                Ok(slice_stores(wired))
            },
            |engines| self.prompts.slice_engine(engines),
        )
    }

    /// The engine [`Self::slice_engine`] resolves through [`Self::resolve`], with the project's
    /// databases read by `wired` and the select given as `ask`; the branch taken is logged with
    /// what chose it.
    ///
    /// `wired` runs only without the flag, which wins over the databases it would read. The
    /// select is offered only among several databases; otherwise the default is the one the
    /// databases decide: YSQL for none, the only one, or the ambiguous-database refusal.
    ///
    /// # Errors
    /// What [`Self::slice_engine`] refuses, or what `wired` or `ask` returns.
    fn engine_or_ask(
        &self,
        flag: Option<&str>,
        wired: impl FnOnce() -> CliResult<Vec<Engine>>,
        ask: impl FnOnce(&[Engine]) -> CliResult<Engine>,
    ) -> CliResult<Engine> {
        let engines = if flag.is_some() { Vec::new() } else { wired()? };
        self.resolve(
            "the slice model's engine",
            flag.map(engine_from_flag),
            (engines.len() > 1).then_some(|| engine_from_select(&engines, ask)),
            || self.engine_from_wired(&engines),
        )
    }

    /// The engine `engines`, the databases `fun.toml` wires, decide without a select: YSQL for
    /// none, the only one, or a refusal among several.
    ///
    /// # Errors
    /// [`CliError::AmbiguousDatabase`] for several databases.
    fn engine_from_wired(&self, engines: &[Engine]) -> CliResult<Engine> {
        match engines {
            [] => Ok(self.default_engine()),
            [only] => Ok(only_engine(only)),
            many => Err(ambiguous_engine(many)),
        }
    }

    /// YSQL, the engine of a slice in a project that wires no database, with a note saying so.
    fn default_engine(&self) -> Engine {
        let engine = Engine::SqlDb;
        debug!(
            engine = engine.dir_name(),
            "no database in fun.toml and no --db: the slice model defaults"
        );
        self.prompts.ui().note(
            "no database in fun.toml; defaulting the slice model to SqlDb (pass --db cql to override)",
        );
        engine
    }

    /// The one domain crate a generator writes into, read: the flag, else the only domain, else a select.
    ///
    /// # Errors
    /// [`CliError::NoDomainCrate`] with no domain, [`CliError::UnknownDomain`] for a name that is
    /// not a domain, [`CliError::AmbiguousDomainCrate`] for several unnamed in an unattended run,
    /// [`CliError::PromptFailed`], [`CliError::FileIo`] or [`CliError::TomlSyntax`] when the
    /// crate's `Cargo.toml` cannot be read or is not valid TOML, and [`CliError::TomlParse`] when
    /// it names no package.
    #[instrument(skip_all, fields(domain = flag, interactive = self.interactive))]
    pub(crate) fn domain_crate(
        &self,
        flag: Option<&str>,
        project: &Project,
    ) -> CliResult<DomainCrate> {
        project.domain_chosen(|crates| {
            self.domain_entry_or_ask(flag, crates, |shown| self.prompts.domain(shown))
        })
    }

    /// The entry of `crates` that [`Self::domain_crate`] reads, with the select given as `ask`,
    /// which returns the entry chosen among those it is shown.
    ///
    /// The step that decides between the select and [`DomainListing::pick`], under a span of its own.
    ///
    /// # Errors
    /// What [`DomainListing::pick`] refuses, or what `ask` returns.
    #[instrument(skip_all, fields(domain = flag, interactive = self.interactive, domains = crates.len()))]
    fn domain_entry_or_ask<'c>(
        &self,
        flag: Option<&str>,
        crates: &'c DomainListing,
        ask: impl FnOnce(&'c DomainListing) -> CliResult<&'c DomainEntry>,
    ) -> CliResult<&'c DomainEntry> {
        self.resolve(
            "the domain crate",
            flag.map(|name| entry_without_select(crates, Some(name))),
            (crates.len() > 1).then_some(|| entry_from_select(crates, ask)),
            || entry_without_select(crates, None),
        )
    }

    /// The domain crates an app depends on, each read: the flag's list, else the only domain,
    /// else a multi-select.
    ///
    /// # Errors
    /// [`CliError::NoDomainCrate`] with no domain, [`CliError::UnknownDomain`] for a name that is
    /// not a domain, [`CliError::AmbiguousDomainCrate`] for several unnamed in an unattended run,
    /// [`CliError::NoDomainChosen`] for a multi-select confirmed with none ticked,
    /// [`CliError::UndeclaredDomain`] for one at `domain/<name>/` that is not a workspace dependency,
    /// [`CliError::PromptFailed`], and [`CliError::FileIo`] or [`CliError::TomlParse`] when a
    /// crate's `Cargo.toml` cannot be read or names no package.
    #[instrument(skip_all, fields(domains = ?flag, interactive = self.interactive))]
    pub(crate) fn app_domains(
        &self,
        flag: Option<&[String]>,
        project: &Project,
    ) -> CliResult<AppDomains> {
        project.domains_chosen(|crates| {
            self.domain_entries_or_ask(flag, crates, |shown| self.prompts.domains(shown))
        })
    }

    /// The entries of `crates` that [`Self::app_domains`] reads, with the multi-select given as
    /// `ask`, which returns the entries ticked among those it is shown.
    ///
    /// The step that decides between the flag, the multi-select and the only domain, under a
    /// span of its own.
    ///
    /// # Errors
    /// What [`DomainListing::pick`] refuses, or what `ask` returns.
    #[instrument(skip_all, fields(domains = ?flag, interactive = self.interactive, listed = crates.len()))]
    fn domain_entries_or_ask<'c>(
        &self,
        flag: Option<&[String]>,
        crates: &'c DomainListing,
        ask: impl FnOnce(&'c DomainListing) -> CliResult<Vec<&'c DomainEntry>>,
    ) -> CliResult<Vec<&'c DomainEntry>> {
        self.resolve(
            "the domain crates of the app",
            flag.map(|names| entries_named(crates, names)),
            (crates.len() > 1).then_some(|| entries_from_select(crates, ask)),
            || entry_without_select(crates, None).map(|only| vec![only]),
        )
    }

    /// The apps a new domain is added to, among the project's `apps`: the flag's list, else a
    /// multi-select with none ticked when attended and the project has an app, else none.
    ///
    /// Each name is taken without the whitespace around it, and a name given again is taken
    /// once.
    ///
    /// # Errors
    /// [`CliError::AppNotFound`] for a name in the flag that is none of `apps`, or
    /// [`CliError::PromptFailed`].
    #[instrument(skip(self, apps), fields(apps = ?flag, listed = apps.len(), interactive = self.interactive))]
    pub(crate) fn domain_apps(
        &self,
        flag: Option<&[String]>,
        apps: &[String],
    ) -> CliResult<Vec<String>> {
        self.apps_or_ask(flag, apps, |shown| self.prompts.apps(shown))
    }

    /// The apps [`Self::domain_apps`] resolves, with the multi-select given as `ask`; where they
    /// came from is logged.
    ///
    /// # Errors
    /// [`CliError::AppNotFound`] for a name in the flag that is none of `apps`, or what `ask`
    /// returns.
    fn apps_or_ask(
        &self,
        flag: Option<&[String]>,
        apps: &[String],
        ask: impl FnOnce(&[String]) -> CliResult<Vec<String>>,
    ) -> CliResult<Vec<String>> {
        self.resolve(
            "the apps that use the domain",
            flag.map(|names| apps_named(names, apps)),
            (!apps.is_empty()).then_some(|| ask(apps)),
            || Ok(Vec::new()),
        )
    }

    /// The apps whose mount lists gain a new `item` (`action`, `slice`): the flag's list, each
    /// of which must depend on the domain, else a multi-select with none ticked of the apps
    /// that depend on the domain and have a surface that serves the item when attended and
    /// there is one, else none.
    ///
    /// Each name is taken without the whitespace around it, and a name given again is taken
    /// once.
    ///
    /// # Errors
    /// [`CliError::AppNotFound`] for a name in the flag that is no app,
    /// [`CliError::AppWithoutDomain`] for one that does not depend on the domain, the error
    /// the manifest of one could not be read with, or [`CliError::PromptFailed`].
    #[instrument(skip(self, apps), fields(apps = ?flag, interactive = self.interactive))]
    pub(crate) fn serving_apps(
        &self,
        item: &str,
        flag: Option<&[String]>,
        apps: ServingApps,
    ) -> CliResult<Vec<String>> {
        self.serving_apps_or_ask(flag, apps, |offered| {
            self.prompts.serving_apps(item, offered)
        })
    }

    /// The apps [`Self::serving_apps`] resolves, with the multi-select given as `ask`; where
    /// they came from is logged.
    ///
    /// # Errors
    /// What [`Self::serving_apps`] refuses for the flag, or what `ask` returns.
    #[instrument(skip_all, fields(offered = Empty))]
    fn serving_apps_or_ask(
        &self,
        flag: Option<&[String]>,
        apps: ServingApps,
        ask: impl FnOnce(&[String]) -> CliResult<Vec<String>>,
    ) -> CliResult<Vec<String>> {
        let offered = apps.offered();
        Span::current().record("offered", offered.join(", "));
        self.resolve(
            "the apps that serve the new item",
            flag.map(|names| {
                let named = apps_named(names, &apps.names())?;
                apps.require_depending(named)
            }),
            (!offered.is_empty()).then_some(|| ask(&offered)),
            || Ok(Vec::new()),
        )
    }

    /// The existing domains a new domain depends on, each read: the flag's list, in the order
    /// named, or none. There is no prompt.
    ///
    /// # Errors
    /// [`CliError::NoDomainCrate`] with no domain, [`CliError::UnknownDomain`] for a name that is
    /// not a domain, [`CliError::UndeclaredDomain`] for one at `domain/<name>/` that is not a
    /// workspace dependency, and [`CliError::FileIo`] or [`CliError::TomlParse`] when a crate's
    /// `Cargo.toml` cannot be read or names no package.
    #[instrument(skip_all, fields(on = ?flag))]
    pub(crate) fn domain_bases(
        &self,
        flag: Option<&[String]>,
        project: &Project,
    ) -> CliResult<Vec<DomainCrate>> {
        let Some(names) = flag else {
            debug!("no --on: the domain depends on no other");
            return Ok(Vec::new());
        };
        let domains = project.domains_chosen(|crates| entries_named(crates, names))?;
        Ok(domains.iter().cloned().collect())
    }

    /// The slice store's backend from the flag, read by [`Engine::parse_slice_flag`]; absent
    /// leaves it to the generator.
    ///
    /// # Errors
    /// [`CliError::InvalidDatabase`] for a value that names no backend, and
    /// [`CliError::NoSliceStore`] for `typeql`.
    #[instrument(skip(self), fields(interactive = self.interactive))]
    pub(crate) fn sync_store(&self, flag: Option<&str>) -> CliResult<Option<Engine>> {
        self.resolve(
            "the slice store's backend",
            flag.map(|value| Engine::parse_slice_flag(value).map(Some)),
            None::<fn() -> CliResult<Option<Engine>>>,
            || Ok(None),
        )
    }

    /// Whether to wire up Tailwind, with the web surface only, from `--tailwind` or a prompt.
    ///
    /// # Errors
    /// [`CliError::PromptFailed`] if the prompt cannot run.
    #[instrument(skip(self), fields(interactive = self.interactive))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    pub(crate) fn tailwind(&self, flag: bool, surfaces: &[Surface]) -> CliResult<bool> {
        if !surfaces.contains(&Surface::Web) {
            debug!(surfaces = ?surfaces, "no web surface: no Tailwind");
            return Ok(false);
        }
        self.resolve(
            "Tailwind",
            flag.then_some(Ok(true)),
            Some(|| self.prompts.tailwind()),
            || Ok(false),
        )
    }

    /// The one place a choice's precedence is decided: the parsed `flag`, else what `ask`
    /// answers in an attended run when the caller offers a prompt, else `default`. The value
    /// is logged under its `choice` name with its [`ValueSource`], once it resolves.
    ///
    /// A caller passes no `ask` for a choice with no prompt, or when its own condition (an app
    /// list that is not empty, an app that serves the item) rules the prompt out.
    ///
    /// # Errors
    /// What the parsed `flag`, `ask` or `default` returns, under the span naming the `choice`.
    #[instrument(skip(self, flag, ask, default), fields(interactive = self.interactive))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "each tracing event's expansion is counted"
    )]
    fn resolve<T: Debug, E>(
        &self,
        choice: &'static str,
        flag: Option<Result<T, E>>,
        ask: Option<impl FnOnce() -> Result<T, E>>,
        default: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        let (value, source) = match (flag, ask) {
            (Some(parsed), _) => (parsed?, ValueSource::Flag),
            (None, Some(ask)) if self.interactive => (ask()?, ValueSource::Prompt),
            (None, _) => (default()?, ValueSource::Default),
        };
        debug!(
            choice,
            ?value,
            source = source.as_str(),
            "resolved a choice"
        );
        Ok(value)
    }
}

/// Where a choice [`PlanResolver::resolve`] made came from: a flag, a prompt, or the default.
///
/// The project, domain and app names, the domain's contents, the surfaces, the databases,
/// Tailwind, the socket port, the apps a new domain or item is added to, the domain crate a
/// generator writes into, the domains an app depends on, the slice store's backend and the
/// slice model's engine, whose select and default depend on `fun.toml`, read only without
/// `--db`, are resolved and logged this way. The domains a new domain depends on, which have no
/// prompt, are decided by a step of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueSource {
    /// The choice's flag, such as `--domain <name>` or `--with <contents>`.
    Flag,
    /// The answer to the prompt of an attended run.
    Prompt,
    /// The default, taken in an unattended run or where the choice offers no prompt: the
    /// project's name for the domain, no contents, the `main` app.
    Default,
}

impl ValueSource {
    /// The source as a log field spells it.
    fn as_str(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Prompt => "prompt",
            Self::Default => "default",
        }
    }
}

/// `engines`, with YSQL added for the slice store when `surfaces` hold `sync` and `engines` no
/// table engine, which is logged.
fn with_sync_store(mut engines: Vec<Engine>, surfaces: &[Surface]) -> Vec<Engine> {
    if surfaces.contains(&Surface::Sync) && !engines.iter().any(Engine::stores_slices) {
        debug!(
            engine = Engine::SqlDb.dir_name(),
            "a sync surface and no table engine: the slice store gets one"
        );
        engines.push(Engine::SqlDb);
    }
    engines
}

/// The engines of `wired` a slice can be stored in, with any left out logged.
fn slice_stores(wired: Vec<Engine>) -> Vec<Engine> {
    let (stores, others): (Vec<Engine>, Vec<Engine>) =
        wired.into_iter().partition(Engine::stores_slices);
    if !others.is_empty() {
        debug!(
            left_out = engine_list(&others),
            "databases that store no slice are not offered for the slice model"
        );
    }
    stores
}

/// `name` as given, once it is valid as a project or app name.
///
/// # Errors
/// [`CliError::Validation`] for a name that breaks a rule of [`ProjectName`].
fn validated_name(name: &str) -> CliResult<String> {
    ProjectName::new(name).validate()?;
    Ok(name.to_owned())
}

/// The entry `ask` chose among `crates`, with the select and its answer logged as the branch taken.
fn entry_from_select<'c>(
    crates: &'c DomainListing,
    ask: impl FnOnce(&'c DomainListing) -> CliResult<&'c DomainEntry>,
) -> CliResult<&'c DomainEntry> {
    debug!(
        domains = crates.len(),
        "several domains and none named: asking which"
    );
    let chosen = ask(crates)?;
    debug!(
        domain = chosen.name(),
        dir = %chosen.dir().display(),
        "domain chosen at the prompt"
    );
    Ok(chosen)
}

/// The engine `--db` names, with the branch taken logged.
///
/// # Errors
/// [`CliError::InvalidDatabase`] for a value that names no backend, and
/// [`CliError::NoSliceStore`] for `typeql`.
fn engine_from_flag(value: &str) -> CliResult<Engine> {
    let engine = Engine::parse_slice_flag(value)?;
    debug!(
        engine = engine.dir_name(),
        "--db names the slice model's backend"
    );
    Ok(engine)
}

/// The project's only database, with the skipped select logged as the branch taken.
fn only_engine(only: &Engine) -> Engine {
    debug!(
        engine = only.dir_name(),
        "no --db: the project's only database"
    );
    only.clone()
}

/// The refusal of several databases with no `--db` and no one to ask, logged as the branch taken.
fn ambiguous_engine(engines: &[Engine]) -> CliError {
    let engines = engine_list(engines);
    debug!(
        engines,
        "refused: several databases, no --db, and no one to ask"
    );
    CliError::AmbiguousDatabase { engines }
}

/// The engine `ask` chose among `engines`, with the select and its answer logged as the branch taken.
fn engine_from_select(
    engines: &[Engine],
    ask: impl FnOnce(&[Engine]) -> CliResult<Engine>,
) -> CliResult<Engine> {
    debug!(
        engines = engine_list(engines),
        "several databases and no --db: asking which"
    );
    let chosen = ask(engines)?;
    debug!(engine = chosen.dir_name(), "engine chosen at the prompt");
    Ok(chosen)
}

/// The directory names of `engines`, joined as the ambiguous-database error lists them.
fn engine_list(engines: &[Engine]) -> String {
    engines
        .iter()
        .map(Engine::dir_name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The entry the flag or the only domain decides, with the skipped select logged as the branch taken.
fn entry_without_select<'c>(
    crates: &'c DomainListing,
    flag: Option<&str>,
) -> CliResult<&'c DomainEntry> {
    debug!(
        domains = crates.len(),
        "no select: the flag or the only domain decides"
    );
    crates.pick(flag)
}

/// The entry of `crates` each of `names` picks, in the order named, with the branch taken logged.
///
/// A name is taken without the whitespace around it, so `--domain "shared, billing"` names two
/// domains. An empty item (`--domain shared,`) names no domain and is refused like any other.
///
/// # Errors
/// What [`DomainListing::pick`] refuses for a name: [`CliError::NoDomainCrate`] or
/// [`CliError::UnknownDomain`].
fn entries_named<'c>(
    crates: &'c DomainListing,
    names: &[String],
) -> CliResult<Vec<&'c DomainEntry>> {
    debug!(
        listed = crates.len(),
        named = names.len(),
        "no multi-select: the flag names the domains"
    );
    names
        .iter()
        .map(|name| crates.pick(Some(name.trim())))
        .collect()
}

/// The entries `ask` ticked among `crates`, with the multi-select and its answer logged as the
/// branch taken.
fn entries_from_select<'c>(
    crates: &'c DomainListing,
    ask: impl FnOnce(&'c DomainListing) -> CliResult<Vec<&'c DomainEntry>>,
) -> CliResult<Vec<&'c DomainEntry>> {
    debug!(
        domains = crates.len(),
        "several domains and none named: asking which ones"
    );
    let chosen = ask(crates)?;
    let names: Vec<&str> = chosen.iter().map(|entry| entry.name()).collect();
    debug!(chosen = names.join(", "), "domains chosen at the prompt");
    Ok(chosen)
}

/// Each of `names` among `apps`, trimmed, each once, in the order named.
///
/// # Errors
/// [`CliError::AppNotFound`] for the first name that is none of `apps`.
#[expect(
    clippy::cognitive_complexity,
    reason = "each tracing event's expansion is counted"
)]
fn apps_named(names: &[String], apps: &[String]) -> CliResult<Vec<String>> {
    let mut chosen: Vec<String> = Vec::new();
    for name in names.iter().map(|name| name.trim()) {
        if !apps.iter().any(|app| app == name) {
            debug!(
                app = name,
                apps = apps.join(", "),
                "refused: no app has that name"
            );
            return Err(CliError::AppNotFound {
                app: name.to_owned(),
            });
        }
        if chosen.iter().any(|held| held == name) {
            debug!(app = name, "the app is named again; taken once");
            continue;
        }
        chosen.push(name.to_owned());
    }
    Ok(chosen)
}

/// Each value read by [`Engine::parse_flag_or_none`], so `none` (or empty) yields no engine;
/// duplicates collapse.
///
/// # Errors
/// [`CliError::InvalidDatabase`] for a value that is not `none`/`sql`/`cql`/`typeql`.
fn parse_dbs(values: &[String]) -> CliResult<Vec<Engine>> {
    let mut engines = Vec::new();
    for value in values {
        let Some(engine) = Engine::parse_flag_or_none(value)? else {
            continue;
        };
        if !engines.contains(&engine) {
            engines.push(engine);
        }
    }
    Ok(engines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CommandContext;
    use crate::helpers::{DomainsProject, ShopProject, assert_span, logged};
    use fundamental::core::Error as _;
    use fundamental::core::validate::ValidationError;

    fn non_interactive() -> ScaffoldPrompts {
        ScaffoldPrompts::new(CommandContext::new(true))
    }

    /// The listing of a project with one crate under `domain/` for each name, and where it lies.
    fn listing(names: &[&str]) -> (DomainsProject, DomainListing) {
        let fixture = DomainsProject::new(names);
        let crates = fixture.project().domain_crates();
        (fixture, crates)
    }

    fn never_selected(_: &DomainListing) -> CliResult<&DomainEntry> {
        panic!("the domain select must not run")
    }

    #[test]
    fn yes_makes_an_attended_run_non_interactive() {
        let p = non_interactive();
        assert!(!PlanResolver::deciding(&p, true, true).interactive());
    }

    #[test]
    fn yes_keeps_an_unattended_run_non_interactive() {
        let p = non_interactive();
        assert!(!PlanResolver::deciding(&p, false, true).interactive());
    }

    #[test]
    fn without_yes_an_attended_run_is_interactive() {
        let p = non_interactive();
        assert!(PlanResolver::deciding(&p, true, false).interactive());
    }

    #[test]
    fn without_yes_an_unattended_run_is_non_interactive() {
        let p = non_interactive();
        assert!(!PlanResolver::deciding(&p, false, false).interactive());
    }

    #[test]
    fn a_run_without_yes_is_interactive_exactly_when_attended() {
        let p = non_interactive();
        assert_eq!(
            PlanResolver::for_run_without_yes(&p).interactive(),
            user_attended()
        );
    }

    #[test]
    fn deciding_whether_a_run_may_ask_logs_attendance_yes_and_the_outcome_once_at_debug() {
        let p = non_interactive();
        let (_resolver, logs) = logged(|| PlanResolver::deciding(&p, true, false));
        let decided: Vec<&str> = logs
            .lines()
            .filter(|line| line.contains("decided whether the run may prompt and confirm"))
            .collect();
        assert_eq!(decided.len(), 1, "{logs}");
        let line = decided[0];
        assert!(line.contains("DEBUG"), "{line}");
        assert!(
            line.contains("attended=true") && line.contains("yes=false"),
            "{line}"
        );
        assert!(line.contains("interactive=true"), "{line}");
    }

    #[test]
    fn the_domain_crate_of_a_project_with_one_domain_is_read_without_a_flag() {
        let p = non_interactive();
        let shop = ShopProject::new();
        let r = PlanResolver::new(&p, false);
        let domain = r.domain_crate(None, shop.project()).unwrap();
        assert_eq!(
            (domain.package(), domain.dir()),
            ("domain_shop", "domain/shop")
        );
    }

    #[test]
    fn the_domain_crate_named_by_the_flag_is_the_one_read() {
        let p = non_interactive();
        let shop = ShopProject::beside_an_undeclared_billing();
        let r = PlanResolver::new(&p, false);
        let domain = r.domain_crate(Some("billing"), shop.project()).unwrap();
        assert_eq!(domain.package(), "domain_billing");
    }

    #[test]
    fn the_domain_crate_choice_is_a_span_carrying_the_flag_and_whether_the_run_is_attended() {
        let p = non_interactive();
        let shop = ShopProject::new();
        let r = PlanResolver::new(&p, false);
        let (domain, logs) = logged(|| r.domain_crate(Some("shop"), shop.project()));
        assert_eq!(domain.unwrap().package(), "domain_shop");
        assert_span(
            &logs,
            "domain_crate",
            &[("domain", "\"shop\""), ("interactive", "false")],
        );
    }

    #[test]
    fn a_domain_crate_that_names_no_package_is_a_parse_error() {
        let p = non_interactive();
        let shop = ShopProject::new();
        shop.put("domain/shop/Cargo.toml", "[features]\n");
        let r = PlanResolver::new(&p, false);
        let err = r.domain_crate(None, shop.project()).unwrap_err();
        assert!(matches!(err, CliError::TomlParse { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_011");
    }

    #[test]
    fn domain_takes_the_flag_over_the_select() {
        let p = non_interactive();
        let (fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, true);
        let entry = r
            .domain_entry_or_ask(Some("shared"), &crates, never_selected)
            .unwrap();
        assert_eq!(entry.dir(), fixture.path("domain/shared"));
    }

    #[test]
    fn domain_is_the_only_one_without_a_select() {
        let p = non_interactive();
        let (fixture, crates) = listing(&["shared"]);
        let r = PlanResolver::new(&p, true);
        let entry = r
            .domain_entry_or_ask(None, &crates, never_selected)
            .unwrap();
        assert_eq!(entry.dir(), fixture.path("domain/shared"));
    }

    #[test]
    fn domain_is_selected_among_several_when_attended() {
        let p = non_interactive();
        let (fixture, crates) = listing(&["shared", "billing"]);
        let r = PlanResolver::new(&p, true);
        let entry = r
            .domain_entry_or_ask(None, &crates, |crates| {
                assert_eq!(crates.names().collect::<Vec<_>>(), ["billing", "shared"]);
                Ok(crates.get(1).expect("two domains are shown"))
            })
            .unwrap();
        assert_eq!(entry.dir(), fixture.path("domain/shared"));
    }

    #[test]
    fn domain_among_several_is_an_error_when_unattended() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, false);
        let err = r
            .domain_entry_or_ask(None, &crates, never_selected)
            .unwrap_err();
        assert!(
            matches!(&err, CliError::AmbiguousDomainCrate { crates } if crates == "billing, shared")
        );
        assert_eq!(err.error_code(), "CLI_053");
        assert!(err.to_string().contains("--domain <name>"), "{err}");
    }

    #[test]
    fn domain_rejects_a_flag_naming_no_domain() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, true);
        let err = r
            .domain_entry_or_ask(Some("nope"), &crates, never_selected)
            .unwrap_err();
        assert!(
            matches!(&err, CliError::UnknownDomain { name, domains } if name == "nope" && domains == "billing, shared")
        );
        assert_eq!(err.error_code(), "CLI_087");
    }

    #[test]
    fn domain_select_failing_is_a_prompt_failure() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, true);
        let err = r
            .domain_entry_or_ask(None, &crates, |_| {
                Err(CliError::PromptFailed {
                    reason: "no terminal".to_string(),
                    source: None,
                })
            })
            .unwrap_err();
        assert!(matches!(err, CliError::PromptFailed { .. }));
        assert_eq!(err.error_code(), "CLI_003");
    }

    #[test]
    fn domain_with_no_domain_crate_is_an_error() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&[]);
        let r = PlanResolver::new(&p, true);
        let err = r
            .domain_entry_or_ask(None, &crates, never_selected)
            .unwrap_err();
        assert!(matches!(err, CliError::NoDomainCrate { .. }));
        assert_eq!(err.error_code(), "CLI_052");
    }

    #[test]
    fn domain_spans_the_flag_and_logs_that_no_select_ran() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, true);
        let ((), text) = logged(|| {
            r.domain_entry_or_ask(Some("shared"), &crates, never_selected)
                .unwrap();
        });
        assert_span(
            &text,
            "domain_entry_or_ask",
            &[("domain", "\"shared\""), ("interactive", "true")],
        );
        assert!(text.contains("no select"), "{text}");
        assert!(!text.contains("chosen at the prompt"), "{text}");
    }

    #[test]
    fn domain_logs_the_select_and_the_domain_it_answered() {
        let p = non_interactive();
        let (fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, true);
        let ((), text) = logged(|| {
            r.domain_entry_or_ask(None, &crates, |crates| {
                Ok(crates.get(0).expect("two domains are shown"))
            })
            .unwrap();
        });
        assert!(text.contains("asking which"), "{text}");
        assert!(text.contains("domains=2"), "{text}");
        assert!(text.contains("domain chosen at the prompt"), "{text}");
        assert!(text.contains("domain=\"billing\""), "{text}");
        let dir = fixture.path("domain/billing");
        assert!(text.contains(&format!("dir={}", dir.display())), "{text}");
        assert!(!text.contains("pick{"), "{text}");
    }

    #[test]
    fn domain_unattended_among_several_logs_the_refusal_under_its_span() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, false);
        let ((), text) = logged(|| {
            r.domain_entry_or_ask(None, &crates, never_selected)
                .unwrap_err();
        });
        assert_span(&text, "domain_entry_or_ask", &[("interactive", "false")]);
        assert!(text.contains("several domains and none named"), "{text}");
        assert!(text.contains("domains=\"billing, shared\""), "{text}");
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| s.to_string()).collect()
    }

    fn never_multi_selected(_: &DomainListing) -> CliResult<Vec<&DomainEntry>> {
        panic!("the domain multi-select must not run")
    }

    fn names<'c>(entries: &[&'c DomainEntry]) -> Vec<&'c str> {
        entries.iter().map(|entry| entry.name()).collect()
    }

    fn never_asked_for_apps(_: &[String]) -> CliResult<Vec<String>> {
        panic!("the apps multi-select must not run")
    }

    #[test]
    fn domain_apps_take_the_flag_over_the_multi_select_in_the_order_named() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let apps = strings(&["main", "web", "worker"]);
        let flag = strings(&["web", " main"]);
        let chosen = r
            .apps_or_ask(Some(&flag), &apps, never_asked_for_apps)
            .unwrap();
        assert_eq!(chosen, ["web", "main"]);
    }

    #[test]
    fn domain_apps_take_an_app_named_twice_once() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let apps = strings(&["main"]);
        let flag = strings(&["main", "main"]);
        let chosen = r
            .apps_or_ask(Some(&flag), &apps, never_asked_for_apps)
            .unwrap();
        assert_eq!(chosen, ["main"]);
    }

    #[test]
    fn domain_apps_reject_a_flag_naming_no_app() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let apps = strings(&["main"]);
        let flag = strings(&["main", "nope"]);
        let err = r
            .apps_or_ask(Some(&flag), &apps, never_asked_for_apps)
            .unwrap_err();
        assert!(
            matches!(&err, CliError::AppNotFound { app } if app == "nope"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_009");
        assert_eq!(err.http_status_code(), 400);
    }

    #[test]
    fn domain_apps_are_multi_selected_when_attended() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let apps = strings(&["main", "web"]);
        let chosen = r
            .apps_or_ask(None, &apps, |shown| {
                assert_eq!(shown, ["main", "web"]);
                Ok(vec!["web".to_owned()])
            })
            .unwrap();
        assert_eq!(chosen, ["web"]);
    }

    #[test]
    fn domain_apps_are_none_when_unattended_without_the_flag() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let apps = strings(&["main", "web"]);
        let chosen = r.apps_or_ask(None, &apps, never_asked_for_apps).unwrap();
        assert!(chosen.is_empty(), "{chosen:?}");
    }

    #[test]
    fn domain_apps_are_not_asked_for_in_a_project_with_no_app() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let chosen = r.apps_or_ask(None, &[], never_asked_for_apps).unwrap();
        assert!(chosen.is_empty(), "{chosen:?}");
    }

    #[test]
    fn domain_apps_multi_select_failing_is_a_prompt_failure() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let apps = strings(&["main"]);
        let err = r
            .apps_or_ask(None, &apps, |_| {
                Err(CliError::PromptFailed {
                    reason: "no terminal".to_owned(),
                    source: None,
                })
            })
            .unwrap_err();
        assert!(matches!(err, CliError::PromptFailed { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_003");
    }

    /// `main` serves and depends, `admin` depends but cannot serve, `www` serves but does not
    /// depend on the domain.
    fn serving() -> ServingApps {
        ServingApps::of(
            "domain_shop",
            &[
                ("main", true, true),
                ("admin", true, false),
                ("www", false, true),
            ],
        )
    }

    #[test]
    fn serving_apps_take_the_flag_over_the_multi_select_in_the_order_named() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let flag = strings(&["admin", " main", "main"]);
        let chosen = r
            .serving_apps_or_ask(Some(&flag), serving(), never_asked_for_apps)
            .unwrap();
        assert_eq!(chosen, ["admin", "main"]);
    }

    #[test]
    fn serving_apps_reject_a_flag_naming_no_app() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let flag = strings(&["nope"]);
        let err = r
            .serving_apps_or_ask(Some(&flag), serving(), never_asked_for_apps)
            .unwrap_err();
        assert!(
            matches!(&err, CliError::AppNotFound { app } if app == "nope"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_009");
    }

    #[test]
    fn serving_apps_reject_a_flag_naming_an_app_that_does_not_depend_on_the_domain() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let flag = strings(&["main", "www"]);
        let err = r
            .serving_apps_or_ask(Some(&flag), serving(), never_asked_for_apps)
            .unwrap_err();
        assert!(
            matches!(&err, CliError::AppWithoutDomain { app, package } if app == "www" && package == "domain_shop"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_094");
        assert_eq!(err.http_status_code(), 400);
    }

    #[test]
    fn serving_apps_offer_only_the_apps_that_serve_and_depend_when_attended() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let chosen = r
            .serving_apps_or_ask(None, serving(), |shown| {
                assert_eq!(shown, ["main"]);
                Ok(vec!["main".to_owned()])
            })
            .unwrap();
        assert_eq!(chosen, ["main"]);
    }

    #[test]
    fn serving_apps_are_none_when_unattended_without_the_flag() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let chosen = r
            .serving_apps_or_ask(None, serving(), never_asked_for_apps)
            .unwrap();
        assert!(chosen.is_empty(), "{chosen:?}");
    }

    #[test]
    fn serving_apps_are_not_asked_for_when_no_app_can_serve() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let apps = ServingApps::of(
            "domain_shop",
            &[("admin", true, false), ("www", false, true)],
        );
        let chosen = r
            .serving_apps_or_ask(None, apps, never_asked_for_apps)
            .unwrap();
        assert!(chosen.is_empty(), "{chosen:?}");
    }

    #[test]
    fn serving_apps_multi_select_failing_is_a_prompt_failure() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let err = r
            .serving_apps_or_ask(None, serving(), |_| {
                Err(CliError::PromptFailed {
                    reason: "no terminal".to_owned(),
                    source: None,
                })
            })
            .unwrap_err();
        assert!(matches!(err, CliError::PromptFailed { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_003");
    }

    #[test]
    fn serving_apps_log_where_they_came_from() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (chosen, logs) =
            logged(|| r.serving_apps_or_ask(None, serving(), never_asked_for_apps));
        assert!(chosen.unwrap().is_empty());
        let resolved = logs
            .lines()
            .find(|line| {
                line.contains("resolved a choice choice=\"the apps that serve the new item\"")
            })
            .unwrap_or_else(|| panic!("no resolved event: {logs}"));
        assert!(
            resolved.contains("source=\"default\"") && resolved.contains("offered=\"main\""),
            "{logs}"
        );
    }

    #[test]
    fn domain_bases_are_none_without_the_flag() {
        let p = non_interactive();
        let fixture = DomainsProject::new(&["shared"]);
        let r = PlanResolver::new(&p, true);
        assert!(r.domain_bases(None, fixture.project()).unwrap().is_empty());
    }

    #[test]
    fn domain_bases_are_the_domains_the_flag_names() {
        let p = non_interactive();
        let shop = ShopProject::beside_a_bare_billing();
        let r = PlanResolver::new(&p, false);
        let flag = strings(&["billing", "shop"]);
        let bases = r.domain_bases(Some(&flag), shop.project()).unwrap();
        let packages: Vec<&str> = bases.iter().map(DomainCrate::package).collect();
        assert_eq!(packages, ["domain_billing", "domain_shop"]);
    }

    #[test]
    fn domain_bases_reject_a_domain_the_workspace_does_not_declare() {
        let p = non_interactive();
        let shop = ShopProject::beside_an_undeclared_billing();
        let r = PlanResolver::new(&p, false);
        let flag = strings(&["billing"]);
        let err = r.domain_bases(Some(&flag), shop.project()).unwrap_err();
        assert!(
            matches!(&err, CliError::UndeclaredDomain { package, .. } if package == "domain_billing"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_089");
    }

    #[test]
    fn domain_apps_log_an_app_named_twice() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let apps = strings(&["main"]);
        let flag = strings(&["main", "main"]);
        let (chosen, logs) = logged(|| r.apps_or_ask(Some(&flag), &apps, never_asked_for_apps));
        assert_eq!(chosen.unwrap(), ["main"]);
        assert!(logs.contains("named again"), "{logs}");
    }

    #[test]
    fn domain_bases_reject_a_flag_naming_no_domain() {
        let p = non_interactive();
        let fixture = DomainsProject::new(&["shared"]);
        let r = PlanResolver::new(&p, true);
        let flag = strings(&["nope"]);
        let err = r.domain_bases(Some(&flag), fixture.project()).unwrap_err();
        assert!(
            matches!(&err, CliError::UnknownDomain { name, domains } if name == "nope" && domains == "shared"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_087");
    }

    #[test]
    fn app_domains_take_the_flag_over_the_multi_select_in_the_order_named() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared", "stock"]);
        let r = PlanResolver::new(&p, true);
        let flag = strings(&["shared", "billing"]);
        let entries = r
            .domain_entries_or_ask(Some(&flag), &crates, never_multi_selected)
            .unwrap();
        assert_eq!(names(&entries), ["shared", "billing"]);
    }

    #[test]
    fn app_domains_are_the_only_domain_without_a_multi_select() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["shared"]);
        let r = PlanResolver::new(&p, true);
        let entries = r
            .domain_entries_or_ask(None, &crates, never_multi_selected)
            .unwrap();
        assert_eq!(names(&entries), ["shared"]);
    }

    #[test]
    fn app_domains_are_multi_selected_among_several_when_attended() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["shared", "billing", "stock"]);
        let r = PlanResolver::new(&p, true);
        let entries = r
            .domain_entries_or_ask(None, &crates, |shown| {
                assert_eq!(
                    shown.names().collect::<Vec<_>>(),
                    ["billing", "shared", "stock"]
                );
                Ok(vec![
                    shown.get(0).expect("billing"),
                    shown.get(2).expect("stock"),
                ])
            })
            .unwrap();
        assert_eq!(names(&entries), ["billing", "stock"]);
    }

    #[test]
    fn app_domains_among_several_are_an_error_when_unattended() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, false);
        let err = r
            .domain_entries_or_ask(None, &crates, never_multi_selected)
            .unwrap_err();
        assert!(
            matches!(&err, CliError::AmbiguousDomainCrate { crates } if crates == "billing, shared")
        );
        assert_eq!(err.error_code(), "CLI_053");
    }

    #[test]
    fn app_domains_reject_a_flag_naming_no_domain() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, true);
        let flag = strings(&["shared", "nope"]);
        let err = r
            .domain_entries_or_ask(Some(&flag), &crates, never_multi_selected)
            .unwrap_err();
        assert!(
            matches!(&err, CliError::UnknownDomain { name, domains } if name == "nope" && domains == "billing, shared")
        );
        assert_eq!(err.error_code(), "CLI_087");
    }

    /// Whether `logs` hold the domain-crate choice `choice` resolving from `source`.
    fn logs_domain_source(logs: &str, choice: &str, source: &str) -> bool {
        logs.lines().any(|line| {
            line.contains(&format!("resolved a choice choice=\"{choice}\""))
                && line.contains(&format!("source=\"{source}\""))
        })
    }

    #[test]
    fn a_flag_decides_the_domain_even_when_attended_among_several() {
        let p = non_interactive();
        let (fixture, crates) = listing(&["billing", "shared", "stock"]);
        let r = PlanResolver::new(&p, true);
        let (entry, logs) =
            logged(|| r.domain_entry_or_ask(Some("shared"), &crates, never_selected));
        assert_eq!(entry.unwrap().dir(), fixture.path("domain/shared"));
        assert!(
            logs_domain_source(&logs, "the domain crate", "flag"),
            "{logs}"
        );
    }

    #[test]
    fn an_attended_run_among_several_domains_and_no_flag_asks() {
        let p = non_interactive();
        let (fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, true);
        let (entry, logs) = logged(|| {
            r.domain_entry_or_ask(None, &crates, |shown| {
                Ok(shown.get(0).expect("two domains are shown"))
            })
        });
        assert_eq!(entry.unwrap().dir(), fixture.path("domain/billing"));
        assert!(
            logs_domain_source(&logs, "the domain crate", "prompt"),
            "{logs}"
        );
    }

    #[test]
    fn an_attended_run_with_one_domain_and_no_flag_does_not_ask() {
        let p = non_interactive();
        let (fixture, crates) = listing(&["shared"]);
        let r = PlanResolver::new(&p, true);
        let (entry, logs) = logged(|| r.domain_entry_or_ask(None, &crates, never_selected));
        assert_eq!(entry.unwrap().dir(), fixture.path("domain/shared"));
        assert!(
            logs_domain_source(&logs, "the domain crate", "default"),
            "{logs}"
        );
    }

    #[test]
    fn an_unattended_run_among_several_domains_and_no_flag_does_not_ask() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, false);
        let (entry, logs) = logged(|| r.domain_entry_or_ask(None, &crates, never_selected));
        let err = entry.unwrap_err();
        assert!(
            matches!(&err, CliError::AmbiguousDomainCrate { crates } if crates == "billing, shared"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_053");
        assert!(!logs.contains("resolved a choice"), "{logs}");
    }

    #[test]
    fn the_domains_of_an_app_log_that_the_flag_named_them() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, true);
        let flag = strings(&["shared"]);
        let (entries, logs) =
            logged(|| r.domain_entries_or_ask(Some(&flag), &crates, never_multi_selected));
        assert_eq!(names(&entries.unwrap()), ["shared"]);
        assert!(
            logs_domain_source(&logs, "the domain crates of the app", "flag"),
            "{logs}"
        );
    }

    #[test]
    fn the_domains_of_an_app_log_that_the_multi_select_chose_them() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, true);
        let (entries, logs) = logged(|| {
            r.domain_entries_or_ask(None, &crates, |shown| {
                Ok(vec![shown.get(1).expect("shared")])
            })
        });
        assert_eq!(names(&entries.unwrap()), ["shared"]);
        assert!(
            logs_domain_source(&logs, "the domain crates of the app", "prompt"),
            "{logs}"
        );
    }

    #[test]
    fn the_domains_of_an_app_log_that_the_only_domain_is_the_default() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["shared"]);
        let r = PlanResolver::new(&p, true);
        let (entries, logs) =
            logged(|| r.domain_entries_or_ask(None, &crates, never_multi_selected));
        assert_eq!(names(&entries.unwrap()), ["shared"]);
        assert!(
            logs_domain_source(&logs, "the domain crates of the app", "default"),
            "{logs}"
        );
    }

    #[test]
    fn app_domains_take_a_name_without_the_whitespace_around_it() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, false);
        let flag = strings(&["shared", " billing "]);
        let entries = r
            .domain_entries_or_ask(Some(&flag), &crates, never_multi_selected)
            .unwrap();
        assert_eq!(names(&entries), ["shared", "billing"]);
    }

    #[test]
    fn app_domains_reject_an_empty_item_of_the_flag() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, false);
        let flag = strings(&["shared", ""]);
        let err = r
            .domain_entries_or_ask(Some(&flag), &crates, never_multi_selected)
            .unwrap_err();
        assert!(
            matches!(&err, CliError::UnknownDomain { name, domains } if name.is_empty() && domains == "billing, shared"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_087");
    }

    #[test]
    fn app_domains_reject_a_flag_that_is_only_whitespace() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["shared"]);
        let r = PlanResolver::new(&p, false);
        let flag = strings(&["  "]);
        let err = r
            .domain_entries_or_ask(Some(&flag), &crates, never_multi_selected)
            .unwrap_err();
        assert!(
            matches!(&err, CliError::UnknownDomain { name, .. } if name.is_empty()),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_087");
    }

    #[test]
    fn app_domains_ticked_as_none_are_refused_once_read() {
        let p = non_interactive();
        let shop = ShopProject::beside_an_undeclared_billing();
        let r = PlanResolver::new(&p, true);
        let err = shop
            .project()
            .domains_chosen(|crates| r.domain_entries_or_ask(None, crates, |_| Ok(Vec::new())))
            .unwrap_err();
        assert!(
            matches!(&err, CliError::NoDomainChosen { domains } if domains == "billing, shop"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_088");
        assert_eq!(err.http_status_code(), 400);
    }

    #[test]
    fn app_domains_named_by_the_flag_are_refused_when_the_workspace_declares_one_of_them_not() {
        let p = non_interactive();
        let shop = ShopProject::beside_an_undeclared_billing();
        let r = PlanResolver::new(&p, false);
        let flag = strings(&["shop", "billing"]);
        let err = r.app_domains(Some(&flag), shop.project()).unwrap_err();
        assert!(
            matches!(&err, CliError::UndeclaredDomain { package, .. } if package == "domain_billing"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_089");
    }

    #[test]
    fn app_domains_with_no_domain_crate_are_an_error() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&[]);
        let r = PlanResolver::new(&p, true);
        let err = r
            .domain_entries_or_ask(None, &crates, never_multi_selected)
            .unwrap_err();
        assert!(matches!(err, CliError::NoDomainCrate { .. }));
        assert_eq!(err.error_code(), "CLI_052");
    }

    #[test]
    fn app_domains_multi_select_failing_is_a_prompt_failure() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, true);
        let err = r
            .domain_entries_or_ask(None, &crates, |_| {
                Err(CliError::PromptFailed {
                    reason: "no terminal".to_string(),
                    source: None,
                })
            })
            .unwrap_err();
        assert!(matches!(err, CliError::PromptFailed { .. }));
        assert_eq!(err.error_code(), "CLI_003");
    }

    #[test]
    fn app_domains_span_the_flag_and_log_that_no_multi_select_ran() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, true);
        let flag = strings(&["shared"]);
        let ((), text) = logged(|| {
            r.domain_entries_or_ask(Some(&flag), &crates, never_multi_selected)
                .unwrap();
        });
        assert_span(
            &text,
            "domain_entries_or_ask",
            &[("domains", "Some([\"shared\"])")],
        );
        assert!(text.contains("listed=2"), "{text}");
        assert!(text.contains("the flag names the domains"), "{text}");
    }

    #[test]
    fn app_domains_log_the_multi_select_and_what_it_answered() {
        let p = non_interactive();
        let (_fixture, crates) = listing(&["billing", "shared"]);
        let r = PlanResolver::new(&p, true);
        let ((), text) = logged(|| {
            r.domain_entries_or_ask(None, &crates, |shown| Ok(shown.iter().collect()))
                .unwrap();
        });
        assert!(text.contains("asking which ones"), "{text}");
        assert!(text.contains("domains chosen at the prompt"), "{text}");
        assert!(text.contains("chosen=\"billing, shared\""), "{text}");
    }

    #[test]
    fn the_domains_of_an_app_named_by_the_flag_are_read() {
        let p = non_interactive();
        let shop = ShopProject::beside_a_bare_billing();
        let r = PlanResolver::new(&p, false);
        let flag = strings(&["shop", "billing"]);
        let domains = r.app_domains(Some(&flag), shop.project()).unwrap();
        assert_eq!(domains.packages(), "domain_shop, domain_billing");
    }

    #[test]
    fn the_only_domain_of_a_project_is_the_apps_without_a_flag() {
        let p = non_interactive();
        let shop = ShopProject::new();
        let r = PlanResolver::new(&p, false);
        let domains = r.app_domains(None, shop.project()).unwrap();
        assert_eq!(domains.packages(), "domain_shop");
    }

    #[test]
    fn name_takes_a_valid_flag() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(r.name(Some("acme")).unwrap(), "acme");
    }

    #[test]
    fn name_rejects_an_invalid_flag() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let err = r.name(Some("1bad")).unwrap_err();
        assert!(matches!(err, CliError::Validation(_)));
    }

    #[test]
    fn name_rejects_an_empty_flag_as_a_validation_failure() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let err = r.name(Some("")).unwrap_err();
        assert!(matches!(err, CliError::Validation(_)), "{err:?}");
    }

    #[test]
    fn name_rejects_an_empty_flag_under_the_validation_code() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(r.name(Some("")).unwrap_err().error_code(), "CLI_004");
    }

    #[test]
    fn app_rejects_an_empty_flag_as_a_validation_failure() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let err = r.app(Some(""), &[Surface::Web]).unwrap_err();
        assert!(matches!(err, CliError::Validation(_)), "{err:?}");
    }

    #[test]
    fn app_rejects_an_empty_flag_under_the_validation_code() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let err = r.app(Some(""), &[Surface::Web]).unwrap_err();
        assert_eq!(err.error_code(), "CLI_004");
    }

    #[test]
    fn resolving_the_domain_is_logged_under_the_span_naming_the_flag_and_the_project() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_domain, logs) = logged(|| r.domain(Some("shop"), "acme"));
        let resolved = logs
            .lines()
            .find(|line| line.contains("resolved a choice choice=\"the domain name\""))
            .unwrap_or_else(|| panic!("no resolved event: {logs}"));
        assert_span(
            resolved,
            "domain",
            &[
                ("flag", "Some(\"shop\")"),
                ("project", "\"acme\""),
                ("interactive", "false"),
            ],
        );
    }

    #[test]
    fn name_missing_in_a_non_interactive_run_is_an_error() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let err = r.name(None).unwrap_err();
        assert!(matches!(err, CliError::MissingProjectName));
        assert_eq!(err.error_code(), "CLI_015");
    }

    #[test]
    fn domain_takes_the_flag_over_the_project_name() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(r.domain(Some("shared"), "acme").unwrap().as_str(), "shared");
    }

    #[test]
    fn domain_defaults_to_the_project_name_with_underscores() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(r.domain(None, "my-app").unwrap().as_str(), "my_app");
    }

    #[test]
    fn domain_flag_is_spelled_with_underscores_too() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(
            r.domain(Some("my-shop"), "acme").unwrap().as_str(),
            "my_shop"
        );
    }

    /// The one rule `--domain <flag>` broke, as the validation failure of the contract reports it.
    fn refused_domain(flag: &str) -> ValidationError {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let err = r.domain(Some(flag), "acme").unwrap_err();
        assert_eq!(err.error_code(), "CLI_004");
        assert_eq!(err.http_status_code(), 400);
        let CliError::Validation(errors) = err else {
            panic!("not a validation failure: {err:?}");
        };
        let [broken] = errors.errors() else {
            panic!("not one broken rule: {errors:?}");
        };
        broken.clone()
    }

    #[test]
    fn domain_reports_a_refused_flag_under_the_domain_name_code() {
        assert_eq!(refused_domain("1bad").code, "CLI_086");
    }

    #[test]
    fn domain_rejects_a_flag_that_starts_with_a_digit() {
        let refusal = refused_domain("1bad");
        assert_eq!(
            refusal.message,
            "Invalid domain name: name must start with a letter or underscore"
        );
    }

    #[test]
    fn domain_rejects_a_flag_with_a_space() {
        let refusal = refused_domain("has space");
        assert!(
            refusal.message.contains("invalid character ' '"),
            "{refusal:?}"
        );
    }

    #[test]
    fn domain_rejects_a_reserved_flag() {
        let refusal = refused_domain("core");
        assert!(
            refusal.message.contains("this name is reserved"),
            "{refusal:?}"
        );
    }

    #[test]
    fn domain_rejects_an_empty_flag() {
        let refusal = refused_domain("");
        assert!(
            refusal.message.contains("name cannot be empty"),
            "{refusal:?}"
        );
    }

    #[test]
    fn domain_resolution_is_a_span_naming_the_flag_and_the_project() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_domain, logs) = logged(|| r.domain(Some("shop"), "acme"));
        assert_span(
            &logs,
            "domain",
            &[
                ("flag", "Some(\"shop\")"),
                ("project", "\"acme\""),
                ("interactive", "false"),
            ],
        );
    }

    #[test]
    fn a_domain_named_by_the_flag_is_logged_with_that_source() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_domain, logs) = logged(|| r.domain(Some("shop"), "acme"));
        assert!(
            logs.contains("value=DomainName(\"shop\")") && logs.contains("source=\"flag\""),
            "{logs}"
        );
    }

    #[test]
    fn a_domain_named_after_the_project_is_logged_with_that_source() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_domain, logs) = logged(|| r.domain(None, "acme"));
        assert!(
            logs.contains("value=DomainName(\"acme\")") && logs.contains("source=\"default\""),
            "{logs}"
        );
    }

    /// An ask that must not run: the unattended run never prompts.
    fn never_asked(_default: &DomainName) -> CliResult<DomainName> {
        panic!("an unattended run asked for the domain name")
    }

    #[test]
    fn an_unattended_run_takes_the_project_name_without_asking() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (domain, logs) = logged(|| r.domain_or_ask(None, "my-app", never_asked));
        assert_eq!(domain.unwrap().as_str(), "my_app");
        assert!(logs.contains("source=\"default\""), "{logs}");
    }

    #[test]
    fn an_attended_run_is_offered_the_project_name_as_the_default() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let mut offered = None;
        r.domain_or_ask(None, "my-app", |default| {
            offered = Some(default.clone());
            Ok(default.clone())
        })
        .unwrap();
        assert_eq!(offered, Some(DomainName::parse("my_app").unwrap()));
    }

    #[test]
    fn an_attended_run_takes_the_answer_to_the_prompt() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (domain, logs) =
            logged(|| r.domain_or_ask(None, "acme", |_default| DomainName::parse("shop")));
        assert_eq!(domain.unwrap().as_str(), "shop");
        assert!(logs.contains("source=\"prompt\""), "{logs}");
    }

    #[test]
    fn an_attended_run_whose_prompt_fails_resolves_no_domain() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let err = r
            .domain_or_ask(None, "acme", |_default| {
                Err(CliError::PromptFailed {
                    reason: "not a terminal".to_owned(),
                    source: None,
                })
            })
            .unwrap_err();
        assert!(matches!(err, CliError::PromptFailed { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_003");
    }

    #[test]
    fn resolving_an_unflagged_domain_is_a_span_naming_the_project_and_attendance() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_domain, logs) = logged(|| r.domain_or_ask(None, "acme", never_asked));
        assert_span(
            &logs,
            "domain_or_ask",
            &[
                ("flag", "None"),
                ("project", "\"acme\""),
                ("interactive", "false"),
            ],
        );
    }

    #[test]
    fn a_project_name_that_cannot_name_a_domain_is_refused_before_asking() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let err = r.domain_or_ask(None, "core", never_asked).unwrap_err();
        assert!(matches!(err, CliError::Validation(_)), "{err:?}");
    }

    fn never_prompted() -> CliResult<u8> {
        panic!("the prompt must not run")
    }

    fn no_default() -> CliResult<u8> {
        panic!("the default must not be taken")
    }

    #[test]
    fn a_choice_takes_the_flag_over_the_prompt_and_logs_that_source() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (value, logs) =
            logged(|| r.resolve("the count", Some(Ok(3)), Some(never_prompted), no_default));
        assert_eq!(value.unwrap(), 3);
        assert!(
            logs.contains("resolved a choice")
                && logs.contains("choice=\"the count\"")
                && logs.contains("value=3")
                && logs.contains("source=\"flag\""),
            "{logs}"
        );
    }

    #[test]
    fn a_choice_without_a_flag_is_asked_for_when_attended() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (value, logs) = logged(|| r.resolve("the count", None, Some(|| Ok(5)), no_default));
        assert_eq!(value.unwrap(), 5);
        assert!(
            logs.contains("value=5") && logs.contains("source=\"prompt\""),
            "{logs}"
        );
    }

    #[test]
    fn a_choice_without_a_flag_takes_the_default_when_unattended() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (value, logs) = logged(|| r.resolve("the count", None, Some(never_prompted), || Ok(7)));
        assert_eq!(value.unwrap(), 7);
        assert!(
            logs.contains("value=7") && logs.contains("source=\"default\""),
            "{logs}"
        );
    }

    #[test]
    fn a_choice_the_caller_offers_no_prompt_for_takes_the_default_when_attended() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (value, logs) =
            logged(|| r.resolve("the count", None, None::<fn() -> CliResult<u8>>, || Ok(7)));
        assert_eq!(value.unwrap(), 7);
        assert!(logs.contains("source=\"default\""), "{logs}");
    }

    #[test]
    fn a_choice_whose_default_fails_resolves_nothing() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (value, logs) = logged(|| {
            r.resolve("the count", None, Some(never_prompted), || {
                Err(CliError::MissingProjectName)
            })
        });
        let err = value.unwrap_err();
        assert!(matches!(err, CliError::MissingProjectName), "{err:?}");
        assert_eq!(err.error_code(), "CLI_015");
        assert!(!logs.contains("resolved a choice"), "{logs}");
    }

    #[test]
    fn a_choice_whose_flag_fails_to_parse_resolves_nothing() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (value, logs) = logged(|| {
            r.resolve(
                "the count",
                Some(Err(CliError::MissingProjectName)),
                Some(never_prompted),
                no_default,
            )
        });
        let err = value.unwrap_err();
        assert!(matches!(err, CliError::MissingProjectName), "{err:?}");
        assert_eq!(err.error_code(), "CLI_015");
        assert!(!logs.contains("resolved a choice"), "{logs}");
    }

    #[test]
    fn a_choice_that_fails_is_logged_under_a_span_naming_it() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_value, logs) = logged(|| {
            r.resolve("the count", None, Some(never_prompted), || {
                Err(CliError::MissingProjectName)
            })
        });
        assert_span(
            &logs,
            "resolve",
            &[("choice", "\"the count\""), ("interactive", "false")],
        );
    }

    /// The project name, the surfaces, the app, the databases, Tailwind and the slice store's
    /// backend each open a span recording the flag given, the surfaces where the choice
    /// depends on them, and whether the run is attended.
    #[test]
    fn each_flag_choice_is_a_span_carrying_its_flag_surfaces_and_attendance() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_logged, logs) = logged(|| {
            let _ = r.name(Some("acme"));
            let _ = r.surfaces(None);
            let _ = r.app(None, &[Surface::Web]);
            let _ = r.databases(None, &[Surface::Api]);
            let _ = r.tailwind(false, &[Surface::Web]);
            let _ = r.sync_store(Some("cql"));
        });
        let unattended = ("interactive", "false");
        assert_span(&logs, "name", &[("flag", "Some(\"acme\")"), unattended]);
        assert_span(&logs, "surfaces", &[("flag", "None"), unattended]);
        assert_span(
            &logs,
            "app",
            &[("flag", "None"), ("surfaces", "[Web]"), unattended],
        );
        assert_span(
            &logs,
            "databases",
            &[("flag", "None"), ("surfaces", "[Api]"), unattended],
        );
        assert_span(
            &logs,
            "tailwind",
            &[("flag", "false"), ("surfaces", "[Web]"), unattended],
        );
        assert_span(
            &logs,
            "sync_store",
            &[("flag", "Some(\"cql\")"), unattended],
        );
    }

    #[test]
    fn no_surface_logs_the_surfaces_that_left_no_database() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_dbs, logs) = logged(|| r.databases(None, &[]));
        assert!(
            logs.contains("no surface: no database surfaces=[]"),
            "{logs}"
        );
    }

    #[test]
    fn no_web_surface_logs_the_surfaces_that_left_no_tailwind() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_tailwind, logs) = logged(|| r.tailwind(true, &[Surface::Api]));
        assert!(
            logs.contains("no web surface: no Tailwind surfaces=[Api]"),
            "{logs}"
        );
    }

    /// Whether `logs` hold the one event of `choice` resolving to `value` from `source`.
    fn logs_choice(logs: &str, choice: &str, value: &str, source: &str) -> bool {
        logs.contains(&format!(
            "resolved a choice choice=\"{choice}\" value={value} source=\"{source}\""
        ))
    }

    #[test]
    fn the_project_name_logs_that_the_flag_gave_it() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_name, logs) = logged(|| r.name(Some("acme")));
        assert!(
            logs_choice(&logs, "the project name", "\"acme\"", "flag"),
            "{logs}"
        );
    }

    #[test]
    fn the_surfaces_log_that_they_are_the_default() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_surfaces, logs) = logged(|| r.surfaces(None));
        assert!(
            logs_choice(&logs, "the surfaces", "[]", "default"),
            "{logs}"
        );
    }

    #[test]
    fn the_surfaces_log_that_the_flag_gave_them() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_surfaces, logs) = logged(|| r.surfaces(Some(&[Surface::Web])));
        assert!(
            logs_choice(&logs, "the surfaces", "[Web]", "flag"),
            "{logs}"
        );
    }

    #[test]
    fn the_app_name_logs_that_it_is_the_default() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_app, logs) = logged(|| r.app(None, &[Surface::Web]));
        assert!(
            logs_choice(&logs, "the app name", "\"main\"", "default"),
            "{logs}"
        );
    }

    #[test]
    fn the_app_name_logs_that_no_surface_leaves_it_the_default() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_app, logs) = logged(|| r.app(Some("billing"), &[]));
        assert!(
            logs.contains("no surface") && logs.contains("app=\"main\""),
            "{logs}"
        );
    }

    #[test]
    fn the_databases_log_that_the_flag_gave_them() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_dbs, logs) = logged(|| r.databases(Some(&strings(&["cql"])), &[Surface::Api]));
        assert!(
            logs_choice(&logs, "the databases", "[CqlDb]", "flag"),
            "{logs}"
        );
    }

    #[test]
    fn the_databases_log_the_sql_store_a_sync_surface_gets() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_dbs, logs) = logged(|| r.databases(None, &[Surface::Sync]));
        assert!(
            logs_choice(&logs, "the databases", "[]", "default")
                && logs.contains("a sync surface and no table engine")
                && logs.contains("engine=\"sql\""),
            "{logs}"
        );
    }

    #[test]
    fn tailwind_logs_that_the_flag_chose_it() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_tailwind, logs) = logged(|| r.tailwind(true, &[Surface::Web]));
        assert!(logs_choice(&logs, "Tailwind", "true", "flag"), "{logs}");
    }

    #[test]
    fn tailwind_logs_that_it_is_off_by_default() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_tailwind, logs) = logged(|| r.tailwind(false, &[Surface::Web]));
        assert!(logs_choice(&logs, "Tailwind", "false", "default"), "{logs}");
    }

    #[test]
    fn the_port_logs_that_the_flag_gave_it() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (_port, logs) = logged(|| r.port(Some(8080), &[Surface::Socket], 9000));
        assert!(
            logs_choice(&logs, "the socket port", "8080", "flag"),
            "{logs}"
        );
    }

    #[test]
    fn the_port_is_the_default_even_when_attended() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (port, logs) = logged(|| r.port(None, &[Surface::Socket], 9000));
        assert_eq!(port, 9000);
        assert!(
            logs_choice(&logs, "the socket port", "9000", "default"),
            "{logs}"
        );
    }

    #[test]
    fn each_source_of_a_value_has_its_own_spelling() {
        let spelled =
            [ValueSource::Flag, ValueSource::Prompt, ValueSource::Default].map(ValueSource::as_str);
        assert_eq!(spelled, ["flag", "prompt", "default"]);
    }

    #[test]
    fn surfaces_flag_beats_the_prompt_and_the_default() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let flag = [Surface::Web, Surface::Api];
        assert_eq!(r.surfaces(Some(&flag)).unwrap(), flag.to_vec());
    }

    #[test]
    fn surfaces_default_to_none_when_non_interactive() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert!(r.surfaces(None).unwrap().is_empty());
    }

    #[test]
    fn app_defaults_to_main_without_a_flag() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(r.app(None, &[Surface::Web]).unwrap(), "main");
    }

    #[test]
    fn app_is_ignored_without_a_surface() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(r.app(Some("billing"), &[]).unwrap(), "main");
    }

    #[test]
    fn port_prefers_the_flag_when_socket_is_selected() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(r.port(Some(8080), &[Surface::Socket], 9000), 8080);
        assert_eq!(r.port(None, &[Surface::Socket], 9000), 9000);
        assert_eq!(r.port(Some(8080), &[Surface::Web], 9500), 9500);
    }

    #[test]
    fn databases_parse_the_flag() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let dbs = r
            .databases(Some(&strings(&["sql", "cql"])), &[Surface::Api])
            .unwrap();
        assert_eq!(dbs, vec![Engine::SqlDb, Engine::CqlDb]);
    }

    #[test]
    fn databases_none_flag_yields_no_engine() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert!(
            r.databases(Some(&strings(&["none"])), &[Surface::Api])
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn databases_reject_an_unknown_engine() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let err = r
            .databases(Some(&strings(&["duckdb"])), &[Surface::Api])
            .unwrap_err();
        assert!(matches!(err, CliError::InvalidDatabase { .. }));
        assert_eq!(err.error_code(), "CLI_016");
    }

    #[test]
    fn databases_take_either_backend_in_any_case_with_spaces_and_skip_none() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let dbs = r
            .databases(
                Some(&strings(&[" CQL ", "None", "", "sql", "Sql"])),
                &[Surface::Api],
            )
            .unwrap();
        assert_eq!(dbs, vec![Engine::CqlDb, Engine::SqlDb]);
    }

    #[test]
    fn databases_refuse_an_unknown_engine_as_given() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let err = r
            .databases(Some(&strings(&["sql", " DuckDB "])), &[Surface::Api])
            .unwrap_err();
        assert!(
            matches!(&err, CliError::InvalidDatabase { value } if value == " DuckDB "),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_016");
    }

    #[test]
    fn databases_default_to_none_when_non_interactive() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert!(r.databases(None, &[Surface::Api]).unwrap().is_empty());
    }

    #[test]
    fn sync_surface_forces_sql_when_no_database_chosen() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(
            r.databases(None, &[Surface::Sync]).unwrap(),
            vec![Engine::SqlDb]
        );
    }

    #[test]
    fn sync_surface_keeps_cql_when_chosen() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(
            r.databases(Some(&strings(&["cql"])), &[Surface::Sync])
                .unwrap(),
            vec![Engine::CqlDb]
        );
    }

    #[test]
    fn sync_surface_with_only_typedb_still_gets_sql_for_its_slice_store() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(
            r.databases(Some(&strings(&["typeql"])), &[Surface::Sync])
                .unwrap(),
            vec![Engine::TypeDb, Engine::SqlDb]
        );
    }

    #[test]
    fn the_db_flag_takes_typedb_alone_or_beside_the_table_engines() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(
            r.databases(Some(&strings(&["typeql"])), &[Surface::Api])
                .unwrap(),
            vec![Engine::TypeDb]
        );
        assert_eq!(
            r.databases(Some(&strings(&["sql", "cql", "TypeQL"])), &[Surface::Api])
                .unwrap(),
            vec![Engine::SqlDb, Engine::CqlDb, Engine::TypeDb]
        );
    }

    #[test]
    fn typedb_is_refused_as_the_sync_store() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let err = r.sync_store(Some("typeql")).unwrap_err();
        assert!(
            matches!(&err, CliError::NoSliceStore { engine } if engine == "typeql"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_112");
    }

    #[test]
    fn sync_store_parses_the_known_backends() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(r.sync_store(None).unwrap(), None);
        assert_eq!(r.sync_store(Some("sql")).unwrap(), Some(Engine::SqlDb));
        assert_eq!(r.sync_store(Some("CQL")).unwrap(), Some(Engine::CqlDb));
    }

    #[test]
    fn sync_store_logs_that_the_flag_named_the_backend() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_store, logs) = logged(|| r.sync_store(Some("cql")));
        assert!(
            logs_choice(&logs, "the slice store's backend", "Some(CqlDb)", "flag"),
            "{logs}"
        );
    }

    #[test]
    fn sync_store_logs_that_it_is_left_to_the_generator_by_default() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (_store, logs) = logged(|| r.sync_store(None));
        assert!(
            logs_choice(&logs, "the slice store's backend", "None", "default"),
            "{logs}"
        );
    }

    #[test]
    fn sync_store_rejects_an_unknown_backend() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let err = r.sync_store(Some("duckdb")).unwrap_err();
        assert!(matches!(err, CliError::InvalidDatabase { .. }));
    }

    #[test]
    fn a_refused_sync_store_backend_is_logged_under_a_span_naming_the_flag() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_store, logs) = logged(|| r.sync_store(Some("duckdb")));
        assert_span(
            &logs,
            "sync_store",
            &[("flag", "Some(\"duckdb\")"), ("interactive", "false")],
        );
    }

    #[test]
    fn tailwind_only_applies_to_the_web_surface() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert!(!r.tailwind(true, &[Surface::Api]).unwrap());
        assert!(r.tailwind(true, &[Surface::Web]).unwrap());
        assert!(!r.tailwind(false, &[Surface::Web]).unwrap());
    }

    fn with(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| (*v).to_owned()).collect()
    }

    fn never_multi_selected_contents() -> CliResult<Vec<DomainContent>> {
        panic!("the contents multi-select must not run")
    }

    #[test]
    fn contents_take_the_flag_over_the_multi_select() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let contents = r
            .contents_or_ask(Some(&with(&["models"])), never_multi_selected_contents)
            .unwrap();
        assert_eq!(contents, [DomainContent::Models]);
    }

    #[test]
    fn contents_are_multi_selected_when_attended_without_a_flag() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let contents = r
            .contents_or_ask(None, || Ok(vec![DomainContent::Slices]))
            .unwrap();
        assert_eq!(contents, [DomainContent::Slices]);
    }

    #[test]
    fn contents_are_none_when_unattended_without_a_flag() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        assert_eq!(
            r.contents_or_ask(None, never_multi_selected_contents)
                .unwrap(),
            []
        );
    }

    #[test]
    fn contents_named_none_are_none_even_when_attended() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let contents = r
            .contents_or_ask(Some(&with(&["none"])), never_multi_selected_contents)
            .unwrap();
        assert_eq!(contents, []);
    }

    #[test]
    fn contents_reject_an_unknown_name_in_the_flag() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let err = r
            .contents_or_ask(
                Some(&with(&["models", "views"])),
                never_multi_selected_contents,
            )
            .unwrap_err();
        assert!(
            matches!(&err, CliError::UnknownDomainContent { value, .. } if value == "views"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_090");
    }

    #[test]
    fn contents_multi_select_failing_is_a_prompt_failure() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let err = r
            .contents_or_ask(None, || {
                Err(CliError::PromptFailed {
                    reason: "prompt failed: not a terminal".to_owned(),
                    source: None,
                })
            })
            .unwrap_err();
        assert_eq!(err.error_code(), "CLI_003");
    }

    #[test]
    fn contents_log_where_they_came_from() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (_contents, logs) = logged(|| r.domain_contents(Some(&with(&["actions"]))));
        assert!(
            logs.contains("choice=\"the domain's contents\"") && logs.contains("value=[Actions]"),
            "{logs}"
        );
        assert!(logs.contains("source=\"flag\""), "{logs}");
    }

    fn never_asked_for_an_engine(_: &[Engine]) -> CliResult<Engine> {
        panic!("the engine select must not run")
    }

    fn never_read() -> CliResult<Vec<Engine>> {
        panic!("fun.toml must not be read when --db names the engine")
    }

    fn wired(engines: &[Engine]) -> impl FnOnce() -> CliResult<Vec<Engine>> {
        let engines = engines.to_vec();
        move || Ok(engines)
    }

    #[test]
    fn the_db_flag_names_the_slice_engine_without_reading_fun_toml() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (engine, logs) =
            logged(|| r.engine_or_ask(Some(" CQL "), never_read, never_asked_for_an_engine));
        assert_eq!(engine.unwrap(), Engine::CqlDb);
        assert!(
            logs.contains("--db names the slice model's backend"),
            "{logs}"
        );
        assert!(logs.contains("engine=\"cql\""), "{logs}");
    }

    #[test]
    fn a_db_flag_naming_no_backend_is_an_invalid_database() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let err = r
            .engine_or_ask(Some("duckdb"), never_read, never_asked_for_an_engine)
            .unwrap_err();
        assert!(
            matches!(&err, CliError::InvalidDatabase { value } if value == "duckdb"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_016");
    }

    #[test]
    fn a_db_flag_naming_typedb_is_refused_for_a_slice() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let err = r
            .engine_or_ask(Some("typeql"), never_read, never_asked_for_an_engine)
            .unwrap_err();
        assert!(matches!(&err, CliError::NoSliceStore { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_112");
    }

    #[test]
    fn a_wired_typedb_database_is_not_a_slice_store() {
        let wired = vec![Engine::SqlDb, Engine::TypeDb];
        let (stores, logs) = logged(|| slice_stores(wired));
        assert_eq!(stores, vec![Engine::SqlDb]);
        assert!(logs.contains("left_out=\"typeql\""), "{logs}");
        assert_eq!(slice_stores(vec![Engine::TypeDb]), Vec::<Engine>::new());
    }

    #[test]
    fn a_project_with_no_database_gives_the_slice_sql() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (engine, logs) =
            logged(|| r.engine_or_ask(None, wired(&[]), never_asked_for_an_engine));
        assert_eq!(engine.unwrap(), Engine::SqlDb);
        assert!(logs.contains("no database in fun.toml"), "{logs}");
        assert!(logs.contains("engine=\"sql\""), "{logs}");
    }

    #[test]
    fn a_project_with_one_database_gives_the_slice_that_one_without_a_select() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (engine, logs) =
            logged(|| r.engine_or_ask(None, wired(&[Engine::CqlDb]), never_asked_for_an_engine));
        assert_eq!(engine.unwrap(), Engine::CqlDb);
        assert!(logs.contains("the project's only database"), "{logs}");
        assert!(logs.contains("engine=\"cql\""), "{logs}");
    }

    #[test]
    fn several_databases_in_an_attended_run_are_offered_in_a_select() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let mut offered = Vec::new();
        let (engine, logs) = logged(|| {
            r.engine_or_ask(None, wired(&[Engine::SqlDb, Engine::CqlDb]), |shown| {
                offered = shown.to_vec();
                Ok(Engine::CqlDb)
            })
        });
        assert_eq!(engine.unwrap(), Engine::CqlDb);
        assert_eq!(offered, vec![Engine::SqlDb, Engine::CqlDb]);
        assert!(logs.contains("asking which"), "{logs}");
        assert!(logs.contains("engines=\"sql, cql\""), "{logs}");
        assert!(logs.contains("engine chosen at the prompt"), "{logs}");
        assert!(logs.contains("engine=\"cql\""), "{logs}");
    }

    #[test]
    fn a_select_that_cannot_run_fails_the_engine_choice() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let err = r
            .engine_or_ask(None, wired(&[Engine::SqlDb, Engine::CqlDb]), |_| {
                Err(CliError::PromptFailed {
                    reason: "prompt failed: not a terminal".to_owned(),
                    source: None,
                })
            })
            .unwrap_err();
        assert!(matches!(err, CliError::PromptFailed { .. }), "{err:?}");
        assert_eq!(err.error_code(), "CLI_003");
    }

    #[test]
    fn several_databases_in_an_unattended_run_are_ambiguous() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, false);
        let (err, logs) = logged(|| {
            r.engine_or_ask(
                None,
                wired(&[Engine::SqlDb, Engine::CqlDb]),
                never_asked_for_an_engine,
            )
            .unwrap_err()
        });
        assert!(
            matches!(&err, CliError::AmbiguousDatabase { engines } if engines == "sql, cql"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_028");
        assert_eq!(err.http_status_code(), 400);
        assert!(logs.contains("refused: several databases"), "{logs}");
    }

    #[test]
    fn a_fun_toml_that_cannot_be_read_fails_the_engine_choice() {
        let p = non_interactive();
        let shop = ShopProject::new();
        shop.put("fun.toml", "[project\n");
        let r = PlanResolver::new(&p, true);
        let err = r.slice_engine(None, shop.project()).unwrap_err();
        assert!(matches!(err, CliError::Manifest(_)), "{err:?}");
    }

    #[test]
    fn the_engine_choice_is_one_span_carrying_the_flag_and_whether_the_run_is_attended() {
        let p = non_interactive();
        let shop = ShopProject::new();
        let r = PlanResolver::new(&p, false);
        let (engine, logs) = logged(|| r.slice_engine(Some(" CQL "), shop.project()));
        assert_eq!(engine.unwrap(), Engine::CqlDb);
        assert_span(
            &logs,
            "slice_engine",
            &[("db", "\" CQL \""), ("interactive", "false")],
        );
        assert!(!logs.contains("engine_or_ask{"), "{logs}");
    }

    #[test]
    fn the_slice_engine_is_the_one_database_the_project_wires() {
        let p = non_interactive();
        let shop = ShopProject::new();
        shop.put(
            "fun.toml",
            "[project]\n\n[apps.www]\nsync = { port = 8787 }\n\n\
             [apps.www.database.cql]\nhosts = [\"127.0.0.1:9042\"]\nkeyspace = \"www\"\n",
        );
        let r = PlanResolver::new(&p, false);
        let (engine, logs) = logged(|| r.slice_engine(None, shop.project()));
        assert_eq!(engine.unwrap(), Engine::CqlDb);
        assert_span(&logs, "slice_engine", &[]);
    }

    #[test]
    fn the_slice_engine_logs_that_the_flag_gave_it() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (engine, logs) =
            logged(|| r.engine_or_ask(Some("cql"), never_read, never_asked_for_an_engine));
        assert_eq!(engine.unwrap(), Engine::CqlDb);
        assert!(
            logs_choice(&logs, "the slice model's engine", "CqlDb", "flag"),
            "{logs}"
        );
    }

    #[test]
    fn the_slice_engine_logs_that_the_select_gave_it() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (engine, logs) = logged(|| {
            r.engine_or_ask(None, wired(&[Engine::SqlDb, Engine::CqlDb]), |_| {
                Ok(Engine::SqlDb)
            })
        });
        assert_eq!(engine.unwrap(), Engine::SqlDb);
        assert!(
            logs_choice(&logs, "the slice model's engine", "SqlDb", "prompt"),
            "{logs}"
        );
    }

    #[test]
    fn the_slice_engine_logs_that_no_database_gives_the_default() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (engine, logs) =
            logged(|| r.engine_or_ask(None, wired(&[]), never_asked_for_an_engine));
        assert_eq!(engine.unwrap(), Engine::SqlDb);
        assert!(
            logs_choice(&logs, "the slice model's engine", "SqlDb", "default"),
            "{logs}"
        );
    }

    #[test]
    fn the_slice_engine_logs_that_the_only_database_is_the_default() {
        let p = non_interactive();
        let r = PlanResolver::new(&p, true);
        let (engine, logs) =
            logged(|| r.engine_or_ask(None, wired(&[Engine::CqlDb]), never_asked_for_an_engine));
        assert_eq!(engine.unwrap(), Engine::CqlDb);
        assert!(
            logs_choice(&logs, "the slice model's engine", "CqlDb", "default"),
            "{logs}"
        );
    }

    #[test]
    fn the_engine_list_joins_the_directory_names() {
        assert_eq!(
            engine_list(&[
                Engine::SqlDb,
                Engine::CqlDb,
                Engine::Other("duck".to_owned())
            ]),
            "sql, cql, duck"
        );
    }
}
