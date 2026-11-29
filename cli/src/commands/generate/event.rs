//! `fun generate event <NAME>`: a domain message type bound to its subject.

use std::fs;
use std::path::PathBuf;

use tracing::{debug, info, instrument, warn};

use super::event_template::event_source;
use super::{
    DomainModuleFile, EventSubject, GenerateEventArgs, ItemName, MountKind, MountWiring,
    MountedItem, target_domain,
};
use crate::commands::add::{DomainFeature, ask_domain_feature};
use crate::commands::scaffold::ScaffoldPrompts;
use crate::helpers::{
    DomainCargoFeature, DomainContent, DomainCrate, DomainModule, DomainProvision, Manifest,
    Project, write_file,
};
use crate::ui::Ui;
use crate::{CliError, CliResult, CommandContext, Surface};

/// The domain module an event is written into.
const EVENTS: DomainModule = DomainModule::Events;

/// Write the event into the domain crate's `src/events/`, bound to `--subject` (by default
/// `events.<name>`), and add the `events` module gated on the `events` feature, and that
/// feature, to a domain that lacks them, each reported. Then add it to the `mount_messages!`
/// list of each worker app `--app` names; at a terminal without the flag, the apps are chosen
/// from those that depend on the domain and run a worker. Each edit is reported, and a list that
/// cannot be edited is left with a warning and the line to paste. Each such app's dependency on
/// the domain is made to ask for `events`, which the module is built under, when it does not
/// yet; a manifest with no list to ask it in is left with a warning. The handlers that subscribe
/// to the event stay in the app.
///
/// # Errors
/// A [`CliError`] for an invalid name, a `--subject` no message can be bound to
/// (`CLI_096`), no project, a project with no domain crate (`CLI_052`), a `--domain` that names
/// no domain (`CLI_087`), several domains and no `--domain` in an unattended run (`CLI_053`), an
/// event file that already exists (`CLI_085`), an `--app` that names no app (`CLI_009`) or one
/// that does not depend on the domain (`CLI_094`), a select that cannot run, a domain crate or
/// app it is wired into whose `Cargo.toml` cannot be read, an `events` feature the domain defines
/// differently (`CLI_091`), an app's `src/lib.rs` that cannot be read, or an unwritable file.
/// Each is refused before anything is written.
#[instrument(
    skip(args, ctx),
    fields(name = %args.name, subject = args.subject, domain = args.domain, app = ?args.app),
    err(Debug)
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
)]
pub(crate) fn run(args: GenerateEventArgs, ctx: CommandContext) -> CliResult<()> {
    let name = ItemName::parse(&args.name)?;
    let subject = EventSubject::resolve(args.subject.as_deref(), &name)?;

    let project = Project::discover()?;
    let prompts = ScaffoldPrompts::new(ctx);
    let domain = target_domain(&prompts, &project, args.domain.as_deref())?;
    let src = domain.dir_under(project.root()).join("src");

    let file = DomainModuleFile::claim(&src, EVENTS, &name)?;

    // Resolved before anything is written, so a refused `--app` leaves the project as it was.
    let wiring = MountWiring::resolve(
        &prompts,
        &project,
        &domain,
        MountedItem::new(MountKind::Event, &domain, name.pascal()),
        args.app.as_deref(),
    )?;
    // Planned before the event is written, so a conflicting feature leaves the domain untouched.
    let provision = DomainProvision::plan(project.root(), &domain, &[DomainContent::Events], &[])?;
    let asks = AppEventsFeatureEdit::plan(&project, &domain, &wiring)?;
    let events_declared = file.write(&event_source(&name, &subject), &provision, prompts.ui())?;

    wiring.apply(&project, prompts.ui())?;
    for ask in &asks {
        ask.apply(&domain, prompts.ui())?;
    }

    info!(
        event = name.snake(),
        subject = subject.as_str(),
        events_declared,
        "generated event"
    );
    print_success(prompts.ui(), &name, &subject, &domain, &wiring);
    Ok(())
}

/// The summary; when `wiring` wires no app, the line to subscribe to the event is printed.
fn print_success(
    ui: &Ui,
    name: &ItemName,
    subject: &EventSubject,
    domain: &DomainCrate,
    wiring: &MountWiring,
) {
    let snake = name.snake();
    ui.blank();
    ui.section(format!(
        "Generated event {snake} (on {}, {})",
        subject.as_str(),
        domain.package()
    ));
    ui.detail(format!("{}/src/{}/{snake}.rs", domain.dir(), EVENTS.name()));
    ui.blank();
    ui.section("Next steps");
    wiring.print_unwired(
        ui,
        "subscribe to it — list it in a worker's `mount_messages!`, or pass `--app`:",
    );
    ui.note("add its fields, then handle it in the app with a `#[subscribe]` handler listed in `mount_workers!`");
    ui.blank();
    ui.command("cargo build");
    ui.blank();
}

/// One app manifest's staged edit asking its dependency on the domain for the `events` feature,
/// for an app the event is wired into, decided before anything is written.
#[derive(Debug)]
struct AppEventsFeatureEdit {
    app: String,
    path: PathBuf,
    outcome: DomainFeature,
}

impl AppEventsFeatureEdit {
    /// What each app `wiring` lists the event in lacks to ask `domain` for `events`: in the
    /// `ssr` feature of a web app, on its dependency line otherwise.
    ///
    /// # Errors
    /// [`CliError::Io`] when `fun.toml` or an app's `Cargo.toml` cannot be read.
    #[instrument(skip_all, fields(package = domain.package()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    fn plan(project: &Project, domain: &DomainCrate, wiring: &MountWiring) -> CliResult<Vec<Self>> {
        let manifest = Manifest::load(&project.manifest_path())?;
        wiring
            .serving_apps()
            .map(|app| {
                let web = manifest.has_surface(app, Surface::Web);
                let path = project.app_dir(app).join("Cargo.toml");
                let text = fs::read_to_string(&path).map_err(|e| CliError::Io {
                    path: path.display().to_string(),
                    reason: e.to_string(),
                })?;
                let outcome = ask_domain_feature(
                    &text,
                    domain.dependency_key(),
                    web,
                    DomainCargoFeature::Events,
                );
                debug!(
                    app,
                    web,
                    ?outcome,
                    "asked the app's domain dependency for `events`"
                );
                Ok(Self {
                    app: app.to_owned(),
                    path,
                    outcome,
                })
            })
            .collect()
    }

    /// Writes the app's manifest when it now asks for `events`, reporting it; one with no list
    /// to ask it in is left with a warning and the feature to enable by hand.
    ///
    /// # Errors
    /// [`CliError::Io`] when the manifest cannot be written.
    #[instrument(skip_all, fields(app = %self.app, package = domain.package()), err(Debug))]
    #[expect(
        clippy::cognitive_complexity,
        reason = "the `err(Debug)` span expands past the threshold whatever the body holds"
    )]
    fn apply(&self, domain: &DomainCrate, ui: &Ui) -> CliResult<()> {
        let app = &self.app;
        let feature = format!("{}/events", domain.dependency_key());
        match &self.outcome {
            DomainFeature::Added(manifest) => {
                write_file(&self.path, manifest)?;
                info!(app, feature, "the app now asks the domain for its events");
                ui.status(format!("asked for `{feature}` in apps/{app}/Cargo.toml"));
            }
            DomainFeature::AlreadyAsked => {
                debug!(
                    app,
                    feature, "the app already asks the domain for its events"
                );
            }
            DomainFeature::NotNeeded => {
                // `ask_domain_feature` is always asked for `events`, so it never answers this;
                // logged as what it would mean rather than as an edit already made.
                debug!(
                    app,
                    feature, "the app's dependency on the domain needs no feature; left as it is"
                );
            }
            DomainFeature::NoListToEdit => {
                warn!(
                    app,
                    feature,
                    "the app manifest has no feature list to ask the domain for its events in; left to enable by hand"
                );
                ui.status(format!(
                    "{} apps/{app}/Cargo.toml was not edited: it has no feature list for the domain. Enable `{feature}` there by hand",
                    ui.warn("warning:"),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::{ShopProject, logged};

    /// The staged edit of `www`'s manifest in `shop`, with `outcome`.
    fn edit_of(shop: &ShopProject, outcome: DomainFeature) -> AppEventsFeatureEdit {
        AppEventsFeatureEdit {
            app: "www".to_owned(),
            path: shop.path("apps/www/Cargo.toml"),
            outcome,
        }
    }

    fn domain_shop() -> DomainCrate {
        DomainCrate::scaffolded_as("shop")
    }

    #[test]
    fn a_manifest_with_no_list_to_ask_in_is_left_as_it_was() {
        let shop = ShopProject::new();
        let before = shop.read("apps/www/Cargo.toml");
        edit_of(&shop, DomainFeature::NoListToEdit)
            .apply(&domain_shop(), &Ui::new(true))
            .expect("nothing to write");
        assert_eq!(shop.read("apps/www/Cargo.toml"), before);
    }

    #[test]
    fn a_manifest_with_no_list_to_ask_in_is_a_warning_naming_the_app_and_the_feature() {
        let shop = ShopProject::new();
        let edit = edit_of(&shop, DomainFeature::NoListToEdit);
        let (applied, logs) = logged(|| edit.apply(&domain_shop(), &Ui::new(true)));
        applied.expect("nothing to write");
        assert!(
            logs.contains("WARN")
                && logs.contains("no feature list to ask the domain for its events in")
                && logs.contains("app=\"www\"")
                && logs.contains("feature=\"domain_shop/events\""),
            "{logs}"
        );
    }

    #[test]
    fn a_manifest_that_now_asks_for_events_is_written() {
        let shop = ShopProject::new();
        let asked = "domain_shop = { workspace = true, features = [\"events\"] }\n".to_owned();
        edit_of(&shop, DomainFeature::Added(asked.clone()))
            .apply(&domain_shop(), &Ui::new(true))
            .expect("written");
        assert_eq!(shop.read("apps/www/Cargo.toml"), asked);
    }
}
