//! The [`CliError`] type returned by `fun` command handlers.

use std::io;
use std::path::{Path, PathBuf};

use fundamental::Error;
use fundamental::authz::AuthzError;
use fundamental::core::validate::ValidationErrors;
use fundamental::nats::NatsError;
use fundamental::seed::SeedError;
use toml_edit::TomlError;

use crate::helpers::ExistingDomain;

/// Errors returned by `fun` command handlers, each with a stable `CLI_0xx` code.
#[derive(Debug, Error)]
pub(crate) enum CliError {
    /// `fun <name>` names no command of `fun`'s and no `fun-<name>` program on `PATH`.
    #[error(
        code = "CLI_078",
        message = "`fun {name}` is no command of fun's, and no fun-{name} program is on PATH; `fun --help` lists fun's own",
        status = 404
    )]
    NoSuchCommand { name: String },

    // CLI_001 is retired, never reused.
    /// A scaffold (`fun new`, `fun add app`, `fun add surface native`, `fun add domain`) would
    /// write files that already exist, or its target directory is itself a file. `files` holds
    /// each, in the order the scaffold writes them, and the message lists them separated by
    /// commas, its verb and pronoun agreeing with their number; nothing is overwritten.
    #[error(
        code = "CLI_105",
        message = "{}",
        scaffold_files_in_the_way(files.as_slice()),
        status = 409
    )]
    ScaffoldFilesExist { files: Vec<PathBuf> },

    /// The supplied project name failed validation.
    #[error(
        code = "CLI_002",
        message = "Invalid project name: {reason}",
        developer_message = "Invalid project name '{name}': {reason}",
        status = 400
    )]
    InvalidProjectName { name: String, reason: String },

    /// The supplied domain name failed validation.
    #[error(
        code = "CLI_086",
        message = "Invalid domain name: {reason}",
        developer_message = "Invalid domain name '{name}': {reason}",
        status = 400
    )]
    InvalidDomainName { name: String, reason: String },

    /// An interactive prompt could not be completed: it could not run on the terminal, with the
    /// `dialoguer` error that says why as its cause (built with [`CliError::prompt_failed`]), or it
    /// answered outside its choices, with no cause.
    #[error(code = "CLI_003", message = "Prompt failed: {reason}", status = 400)]
    PromptFailed {
        reason: String,
        #[source]
        source: Option<dialoguer::Error>,
    },

    /// One or more validation checks failed.
    #[error(code = "CLI_004", message = "Validation failed: {0}", status = 400)]
    Validation(
        #[from]
        #[source]
        ValidationErrors,
    ),

    /// The environment gate refused seeding; forwards the `SEED_0xx` code.
    #[error(transparent)]
    Seed(#[from] SeedError),

    /// A web bundle build failed; forwards the `BUILD_0xx` code.
    #[error(transparent)]
    Build(#[from] fundamental::build::BuildError),

    /// A package could not be made. Transparent: forwards the `PKG_0xx` code.
    #[error(transparent)]
    Package(#[from] fundamental_package::PackageError),

    /// The project's manifest could not be read, or an edit to it was refused.
    #[error(transparent)]
    Manifest(#[from] fundamental_manifest::ManifestError),

    /// `fun manifest show` was asked for a key the manifest does not have.
    #[error(
        code = "CLI_056",
        message = "The manifest has no `{key}`",
        developer_message = "No file of the manifest defines `{key}`; `fun manifest show` prints a key that is written",
        status = 404
    )]
    ManifestKeyAbsent { key: String },

    /// `fun test` ran, and tests failed; each is named above the error.
    #[error(
        code = "CLI_059",
        message = "{failed} test(s) failed, each named above; the whole report is {report}",
        status = 422
    )]
    TestsFailed { failed: usize, report: String },

    /// `fun test` has no verdict: nextest could not run, or left no readable report.
    #[error(
        code = "CLI_060",
        message = "The tests have no verdict: {reason}",
        status = 500
    )]
    TestsDidNotRun { reason: String },

    /// `fun bench` could not run a layer: no bench target, a missing tool, or unreadable counts.
    #[error(
        code = "CLI_082",
        message = "The benchmarks did not run: {reason}",
        status = 500
    )]
    BenchDidNotRun { reason: String },

    /// A bench program of `fun bench` failed; its own output above says why.
    #[error(
        code = "CLI_083",
        message = "the {layer} bench of {package} failed; its output above says why",
        status = 422
    )]
    BenchFailed { layer: String, package: String },

    /// The instruction counts differ from the committed baseline.
    #[error(code = "CLI_084", message = "{reason}", status = 422)]
    BenchRegressed { reason: String },

    /// `fun package` was run on a checkout that differs from its commit.
    #[error(
        code = "CLI_072",
        message = "the checkout differs from its commit ({changes}); a package names the commit it was built from, so commit or set aside the changes first",
        status = 409
    )]
    PackageFromChangedTree { changes: String },

    /// `fun keys mint` was asked for a key version whose file already exists.
    #[error(
        code = "CLI_073",
        message = "{path} already holds a key; a key is never overwritten, because what it sealed would no longer open. Mint the next version instead",
        status = 409
    )]
    KeyExists { path: String },

    /// `fun keys mint` could not write its key file.
    #[error(
        code = "CLI_074",
        message = "the key file {path} could not be written: {reason}",
        status = 500
    )]
    KeyUnwritable { path: String, reason: String },

    /// `fun keys stale` counted a value that is not under its field's current key.
    #[error(
        code = "CLI_130",
        message = "Encrypted values are still under an older key version, or under a key the app does not hold, so no key version can be retired yet; the lines above say which models. Run `fun keys reseal`, then this again",
        status = 409
    )]
    KeysStale,

    /// `fun keys reseal` ran, and at least one model's run was not clean.
    #[error(
        code = "CLI_131",
        message = "The reseal left values under an older key: their key is not held, they do not open, or --max-batches stopped the run first; the lines above say which models. Run it again once every key they name is held",
        status = 409
    )]
    ResealNotClean,

    /// The migrate binary could not run `stale` or `reseal`, and exited with a failure.
    #[error(
        code = "CLI_132",
        message = "`{command}` failed (the migrate binary exited with code {code}); its output above says why",
        status = 500
    )]
    KeysCommandFailed { command: String, code: i32 },

    /// `fun keys mint` was given a purpose that is not one plain name.
    #[error(
        code = "CLI_075",
        message = "`{purpose}` is not a key purpose: a purpose is one name of letters, digits, dots, dashes and underscores, as the code that reads it spells it",
        status = 400
    )]
    KeyPurposeInvalid { purpose: String },

    /// A crate's messages, or the workspace's list of crates, could not be read.
    #[error(
        code = "CLI_076",
        message = "Could not read the messages of {package}: {problems}",
        status = 500
    )]
    MessagesUnreadable { package: String, problems: String },

    /// The project's policy makes some of its messages' gaps errors.
    #[error(
        code = "CLI_077",
        message = "{count} message gap(s) are errors under the project's policy",
        status = 400
    )]
    MessagesRefused { count: usize },

    /// `fun names check` found mounted names that their app's `names.lock` does not hold.
    #[error(
        code = "CLI_107",
        message = "{count} mounted name(s) are not recorded in their app's names.lock; run `fun build` and commit the file",
        status = 400
    )]
    NamesFileStale { count: usize },

    /// `fun names check` could not tell the stored name of markers an app mounts.
    #[error(
        code = "CLI_108",
        message = "The stored name of {count} mounted marker(s) could not be told from the sources, so names.lock cannot be checked",
        developer_message = "Each marker in `mount_jobs!`, `mount_slices!` and `mount_projections!` is traced to the `#[job]`, `#[slice]` or `#[projection]` function that declares it, in the app or in a `domain/` or `crates/` crate of the project; name the marker by its crate's path when two crates declare one of the same name",
        status = 400
    )]
    MountedNamesUnknown { count: usize },

    /// A line of an app's `names.lock` is not `<kind> <name>`.
    #[error(
        code = "CLI_109",
        message = "{path}: line {line} is `{text}`, and a line is `job <name>`, `slice <name>` or `projection <name>`",
        status = 400
    )]
    NamesFileShape {
        path: String,
        line: usize,
        text: String,
    },

    /// Local origins could not be set up, trusted, claimed or given back; forwards `LOCAL_0xx`.
    #[error(transparent)]
    Local(#[from] fundamental_local::LocalError),

    /// The seeder binary could not be launched, with the I/O error that says why.
    #[error(
        code = "CLI_005",
        message = "Could not start the seeder binary {bin}",
        developer_message = "Failed to spawn `cargo run --bin {bin}`: {source}",
        status = 500
    )]
    SeedSpawn {
        bin: String,
        #[source]
        source: io::Error,
    },

    /// The seeder binary ran but exited with a non-zero status.
    #[error(
        code = "CLI_006",
        message = "Seeding failed (the seeder exited with code {code})",
        status = 500
    )]
    SeedFailed { code: i32 },

    /// The migration binary could not be launched, with the I/O error that says why.
    #[error(
        code = "CLI_017",
        message = "Could not start the migration binary {bin}",
        developer_message = "Failed to spawn `cargo run --bin {bin}`: {source}",
        status = 500
    )]
    MigrateSpawn {
        bin: String,
        #[source]
        source: io::Error,
    },

    /// `fun migrate verify` could not name the base its branch is verified against.
    #[error(
        code = "CLI_079",
        message = "The base {base} names no commit to verify against: {reason}; pass one with --base <revision>",
        status = 400
    )]
    VerifyBaseUnresolved { base: String, reason: String },

    /// `fun migrate` was given no `--app` and found no app with a migration binary.
    #[error(
        code = "CLI_080",
        message = "No app has a migration binary (`src/bin/migrate.rs`, or a `[[bin]]` named `<app>-migrate` or `migrate`), so there is nothing to migrate or verify",
        status = 404
    )]
    NoMigrator,

    /// `fun migrate` was given no `--app` and found several apps with a migration binary.
    #[error(
        code = "CLI_111",
        message = "Several apps have a migration binary ({apps}); pass --app <name> to choose one",
        status = 400
    )]
    AmbiguousMigrateApp {
        /// The comma-separated apps that have one.
        apps: String,
    },

    /// `fun migrate rebase` could not name the commit its branch is rebased on.
    #[error(
        code = "CLI_081",
        message = "The upstream {upstream} names no commit to rebase on: {reason}; fetch it (`git fetch origin`), or name one: `fun migrate rebase <upstream>`",
        status = 400
    )]
    RebaseUpstreamUnresolved { upstream: String, reason: String },

    /// The migration binary ran but exited with a non-zero status.
    #[error(
        code = "CLI_018",
        message = "Migration failed (the migrate binary exited with code {code})",
        status = 500
    )]
    MigrateFailed { code: i32 },

    /// A failure described in words with no file path; a file or directory that cannot be read
    /// or written is [`Self::FileIo`], and a program that cannot be started is
    /// [`Self::CommandSpawn`].
    #[error(
        code = "CLI_007",
        message = "Could not write project files",
        developer_message = "Failed to write {path}: {reason}",
        status = 500
    )]
    Io { path: String, reason: String },

    /// A file or directory could not be read or written, with the I/O error that says why.
    /// Built with [`CliError::file_io`]; [`Self::Io`] is for a failure described in words.
    #[error(
        code = "CLI_102",
        message = "Could not read or write {path}",
        developer_message = "Failed to read or write {path}: {source}",
        status = 500
    )]
    FileIo {
        path: String,
        #[source]
        source: io::Error,
    },

    /// A JSON file could not be parsed, or its edited value serialised again, with the
    /// `serde_json` error that says why. Built with [`CliError::json`].
    #[error(
        code = "CLI_104",
        message = "Could not parse or serialise {path} as JSON",
        developer_message = "Failed to parse or serialise {path} as JSON: {source}",
        status = 500
    )]
    Json {
        path: String,
        #[source]
        source: serde_json::Error,
    },

    /// The command was run outside any Fundamental project.
    #[error(
        code = "CLI_008",
        message = "Not inside a Fundamental project (no fun.toml found in this or any parent directory)",
        developer_message = "Searched from {start} upward and found no fun.toml",
        status = 400
    )]
    NotInProject { start: String },

    /// The named app does not exist in `fun.toml`.
    #[error(
        code = "CLI_009",
        message = "App '{app}' not found in fun.toml",
        status = 400
    )]
    AppNotFound { app: String },

    /// The item being added already exists in `fun.toml`.
    #[error(
        code = "CLI_010",
        message = "{what} already exists: {name}",
        developer_message = "{what} '{name}' is already defined in fun.toml",
        status = 400
    )]
    AlreadyExists { what: String, name: String },

    /// The project's `fun.toml` could not be parsed.
    #[error(
        code = "CLI_011",
        message = "Could not parse fun.toml",
        developer_message = "Failed to parse {path}: {reason}",
        status = 500
    )]
    TomlParse { path: String, reason: String },

    /// A TOML file is not valid TOML, with the parser's error that says where. Built with
    /// [`CliError::toml_syntax`]; [`Self::TomlParse`] is for a valid file of the wrong shape.
    #[error(
        code = "CLI_103",
        message = "{path} is not valid TOML",
        developer_message = "Failed to parse {path}: {source}",
        status = 500
    )]
    TomlSyntax {
        path: String,
        #[source]
        source: TomlError,
    },

    /// A supplied model name was not a valid Rust type identifier.
    #[error(
        code = "CLI_012",
        message = "Invalid model name: {reason}",
        developer_message = "Invalid model name '{name}': {reason}",
        status = 400
    )]
    InvalidModelName { name: String, reason: String },

    /// A `-f name:type` field specification could not be parsed or validated.
    #[error(
        code = "CLI_013",
        message = "Invalid field '{spec}': {reason}",
        status = 400
    )]
    InvalidField { spec: String, reason: String },

    /// `fun seed` found several apps with seeds and no `--app`.
    #[error(
        code = "CLI_014",
        message = "Multiple apps define seeds ({apps}); pass --app <name> to choose one",
        status = 400
    )]
    AmbiguousSeedApp { apps: String },

    /// `fun new` was run non-interactively (`--yes`) without a project name.
    #[error(
        code = "CLI_015",
        message = "A project name is required",
        developer_message = "`fun new` needs a name argument when run with --yes",
        status = 400
    )]
    MissingProjectName,

    /// An unknown `--db` value was supplied to `fun new`, `fun generate model` or
    /// `fun generate slice`.
    #[error(
        code = "CLI_016",
        message = "Unknown database '{value}'; expected none, sql, cql, or typeql",
        status = 400
    )]
    InvalidDatabase { value: String },

    /// `--db` or `--sync-store` named TypeDB for a slice, which only a table engine stores.
    #[error(
        code = "CLI_112",
        message = "`{engine}` stores no slice: a slice's rows sync from a table engine; pass `--db sql` or `--db cql`",
        status = 400
    )]
    NoSliceStore { engine: String },

    /// `fun generate model` was given something only a TypeDB model has (`--role`, `@unique`,
    /// `@key`) for another backend, or something a TypeDB entity or relation cannot have.
    #[error(
        code = "CLI_113",
        message = "`{option}` does not apply here: {reason}",
        status = 400
    )]
    ModelOptionRefused { option: String, reason: String },

    /// A file `fun` registers TypeDB models in (a crate's `models/typedb.rs`, an app's
    /// `typedb.rs`) no longer has the shape `fun` wrote it in, so the model was not registered.
    #[error(
        code = "CLI_116",
        message = "{path} is not the TypeDB registry `fun` writes: {reason}; add `{entry}` to it by hand",
        status = 409
    )]
    RegistryShape {
        path: String,
        reason: String,
        entry: String,
    },

    /// `fun add migrations --engine typeql` named an app with no server binary to migrate from.
    #[error(
        code = "CLI_117",
        message = "app '{app}' has no `src/main.rs`: a TypeDB database is migrated by an app that runs on a server",
        status = 400
    )]
    NoServerBinary { app: String },

    /// A `--role name:Player` specification could not be parsed or validated.
    #[error(
        code = "CLI_114",
        message = "Invalid role '{spec}': {reason}",
        status = 400
    )]
    InvalidRole { spec: String, reason: String },

    /// A `--role` named a player that is no `#[derive(Entity)]` model of the crate the relation
    /// goes into: no `models/<player>.rs`, or no such entity with an `#[entity(id)]` field in it.
    #[error(
        code = "CLI_115",
        message = "`{player}` is no entity in {path}: {reason}. Generate it first with `fun generate model {player} --db typeql`",
        status = 404
    )]
    UnknownPlayer {
        player: String,
        path: String,
        reason: String,
    },

    /// The `fun dev` server process exited with a non-zero status.
    #[error(
        code = "CLI_022",
        message = "the dev server exited with status {code}",
        status = 500
    )]
    DevServerFailed { code: i32 },

    /// A web app's configured `css_command` exited with a non-zero status.
    #[error(
        code = "CLI_023",
        message = "the css_command exited with status {code}",
        status = 500
    )]
    CssCommandFailed { code: i32 },

    /// `fun dev`/`fun build` was run in a project that declares no apps.
    #[error(
        code = "CLI_024",
        message = "this project has no apps; add one with `fun add app <name>` or scaffold a surface with `fun new`",
        status = 400
    )]
    NoApps,

    /// `fun dev`/`fun build` found several apps and none was named.
    #[error(
        code = "CLI_025",
        message = "this project has multiple apps ({apps}); choose one, e.g. `fun dev <app>`",
        status = 400
    )]
    AmbiguousApps { apps: String },

    /// `fun generate` found no domain crate to scaffold into.
    #[error(
        code = "CLI_052",
        message = "no domain crate under {domain} — `fun generate` writes into a domain crate, and this project has none",
        status = 400
    )]
    NoDomainCrate { domain: String },

    /// A command found several domain crates and was not told which to use.
    #[error(
        code = "CLI_053",
        message = "several domain crates ({crates}) — name one with `--domain <name>`; `fun add app` and `fun add surface web` also take a list, `--domain <name>,<name>`",
        status = 400
    )]
    AmbiguousDomainCrate { crates: String },

    /// A `fun generate` target file already exists; a generator never overwrites one.
    #[error(
        code = "CLI_085",
        message = "{path} already exists; `fun generate` never overwrites a file, since that would discard its edits. Pick another name, or move the file away first",
        status = 409
    )]
    GeneratedFileExists { path: String },

    /// `--domain` named a domain the project does not have.
    #[error(
        code = "CLI_087",
        message = "no domain named `{name}` — the project's domains are: {domains}",
        status = 400
    )]
    UnknownDomain { name: String, domains: String },

    /// The select of an app's domains was confirmed with none ticked.
    #[error(
        code = "CLI_088",
        message = "no domain chosen ({domains}) — an app depends on at least one; tick one, or name them with `--domain <list>`",
        status = 400
    )]
    NoDomainChosen { domains: String },

    /// A domain chosen for an app is not declared in the root `[workspace.dependencies]`.
    #[error(
        code = "CLI_089",
        message = "the domain crate `{package}` is not in the root [workspace.dependencies], so an app cannot depend on it under its own name — add `{line}` there",
        status = 400
    )]
    UndeclaredDomain { package: String, line: String },

    /// `--with` named something that is no kind of domain code.
    #[error(
        code = "CLI_090",
        message = "unknown domain content '{value}'; expected {valid}",
        status = 400
    )]
    UnknownDomainContent { value: String, valid: String },

    /// A domain crate defines a feature a command needs without an entry the command needs it
    /// to list, so the command refuses rather than edit a deliberate definition.
    #[error(
        code = "CLI_091",
        message = "the domain crate `{package}` defines its `{feature}` feature differently — it must list {expected}; change it there, or remove it to have it written for you",
        status = 409
    )]
    DomainFeatureConflict {
        package: String,
        feature: String,
        expected: String,
    },

    /// `fun add domain` named a domain the project already has, as a directory under `domain/`
    /// or a package the root `[workspace.dependencies]` declares.
    #[error(
        code = "CLI_092",
        message = "the domain `{name}` already exists ({found}); `fun add domain` never writes over a domain, so pick another name",
        status = 409
    )]
    DomainExists { name: String, found: ExistingDomain },

    /// `fun add domain` ran in a project whose `domain/` is itself the one domain crate.
    #[error(
        code = "CLI_093",
        message = "this project's `domain/` is itself its one domain crate (the package `{package}`), so no second domain can sit beside it. Move it by hand first: move `domain/` to `domain/<name>/` and rename its package to `domain_<name>`; in the root Cargo.toml, list `\"domain/<name>\"` in `[workspace] members` in its place and add `domain_<name> = {{ path = \"domain/<name>\" }}` to `[workspace.dependencies]`; in each app, replace `domain = {{ path = … }}` with `domain_<name> = {{ workspace = true }}` keeping its features, rename its `domain/…` feature entries to `domain_<name>/…` and its `domain::` paths to `domain_<name>::`. Then run `fun add domain` again",
        status = 409
    )]
    SingleDomainLayout { package: String },

    /// A generator's `--app` named an app that does not depend on the domain it writes into.
    #[error(
        code = "CLI_094",
        message = "the app `{app}` does not depend on `{package}`, so it cannot serve what is generated there; leave it out of `--app`, or make it depend on the domain first (`fun add domain --app` does this for a new domain)",
        status = 400
    )]
    AppWithoutDomain { app: String, package: String },

    /// A `fun generate projection --source` was not a Rust path to a model of the domain crate.
    #[error(
        code = "CLI_095",
        message = "invalid projection source '{value}': {reason}; name a syncable model by its path in the domain crate, e.g. `--source slices::MineRow`",
        status = 400
    )]
    InvalidProjectionSource { value: String, reason: String },

    /// A `fun generate event --subject` was not a subject a message can be published on.
    #[error(
        code = "CLI_096",
        message = "invalid event subject '{value}': {source}; name a dotted subject without wildcards, e.g. `--subject shop.orders.placed`",
        status = 400
    )]
    InvalidEventSubject {
        value: String,
        #[source]
        source: NatsError,
    },

    /// `fun add authz` found the app's authorization module already written; it never
    /// overwrites one.
    #[error(
        code = "CLI_097",
        message = "{path} already exists; `fun add authz` never overwrites it, since that would discard the schema it assembles. Add a namespace to its `assemble_schema!` list with `fun generate namespace <name> --app <app>`, or move the file away first",
        status = 409
    )]
    AuthzModuleExists { path: String },

    /// `fun generate message` named a message the domain's source language already declares;
    /// the file is left as it was.
    #[error(
        code = "CLI_098",
        message = "the message `{id}` already exists in {path}; `fun generate message` never changes a message it did not add. Pick another name, or edit that message in place",
        status = 409
    )]
    MessageExists { id: String, path: String },

    /// `fun generate message` was given a name that is no message id.
    #[error(
        code = "CLI_099",
        message = "invalid message name '{value}': {reason}; name it by its dotted id, each part a lowercase letter then lowercase letters, digits and underscores, e.g. `panel.save_for_owner`",
        status = 400
    )]
    InvalidMessageName { value: String, reason: String },

    /// `fun generate message --text` was not a MessageFormat 2 message, or would not stay one
    /// line of the source-language file.
    #[error(
        code = "CLI_100",
        message = "invalid text for the message `{id}`: {problems}; give one line of MessageFormat 2, e.g. `--text 'Hello {{$name}}'`, with a literal `{{`, `}}` or `\\` escaped by a `\\`",
        status = 400
    )]
    InvalidMessageText { id: String, problems: String },

    /// A domain crate's `build.rs` does something other than build its messages, so the messages
    /// build cannot be added to it without editing it.
    #[error(
        code = "CLI_101",
        message = "{path} already exists and does not build the crate's messages; `fun` never edits a build script it did not write. Call `fundamental_messages_build::generate();` from its `main` yourself, with `fundamental_messages_build` under `[build-dependencies]`",
        status = 409
    )]
    BuildScriptTaken { path: String },

    /// `fun build`'s `cargo build` for the app exited with a non-zero status.
    #[error(
        code = "CLI_026",
        message = "the build exited with status {code}",
        status = 500
    )]
    BuildFailed { code: i32 },

    /// `fun dev <app> <surface>` named a surface the app does not declare.
    #[error(
        code = "CLI_027",
        message = "app '{app}' does not declare a '{surface}' surface",
        status = 400
    )]
    SurfaceNotDeclared { app: String, surface: String },

    /// `fun generate slice` found several databases and no `--db`.
    #[error(
        code = "CLI_028",
        message = "this project wires multiple databases ({engines}); choose the slice model's backend with `--db sql` or `--db cql`",
        status = 400
    )]
    AmbiguousDatabase { engines: String },

    /// `fun dev` mixed a runs-alone surface (native) with others in one run.
    #[error(
        code = "CLI_029",
        message = "the {surface} surface runs as its own app process; run `fun dev {app} {surface}` by itself (server surfaces run with `fun dev {app} <surface>...`)",
        status = 400
    )]
    SurfaceRunsAlone { app: String, surface: String },

    /// A mobile native flow needs the Tauri CLI and `cargo tauri` is not installed.
    #[error(
        code = "CLI_030",
        message = "the Tauri CLI is required for iOS/Android runs; install it with `cargo install tauri-cli --locked`",
        status = 500
    )]
    TauriCliMissing,

    /// The CLI reached a state its own control flow rules out: a bug in `fun`.
    #[error(
        code = "CLI_031",
        message = "internal error: {detail}; this is a bug in fun — please report it",
        status = 500
    )]
    Internal { detail: String },

    /// A program `fun` runs (`cargo`, `git`, `sh`, `wasm-pack`, a `fun-<name>` command) could
    /// not be started, with the I/O error that says why. Built with [`CliError::command_spawn`].
    #[error(
        code = "CLI_032",
        message = "Could not start {bin}",
        developer_message = "Failed to spawn `{bin}`: {source}",
        status = 500
    )]
    CommandSpawn {
        bin: String,
        #[source]
        source: io::Error,
    },

    /// A `fun run` command ran but exited with a non-zero status.
    #[error(
        code = "CLI_033",
        message = "Command failed (exited with code {code})",
        status = 500
    )]
    CommandFailed { code: i32 },

    /// The app's binary refused a `fun export`: its own log names the page and why.
    #[error(
        code = "CLI_133",
        message = "the app could not be exported (its binary exited with code {code})",
        status = 500
    )]
    ExportFailed { code: i32 },

    /// `cargo metadata` started but could not say where the workspace builds: it exited
    /// non-zero (`reason` holds its standard error), answered something that is not JSON (the
    /// `serde_json` error is the cause), or named no `target_directory`.
    #[error(
        code = "CLI_106",
        message = "cargo metadata could not say where the build goes: {reason}",
        status = 500
    )]
    CargoMetadataFailed {
        reason: String,
        #[source]
        source: Option<serde_json::Error>,
    },

    // CLI_034 is retired, never reused.
    /// `fun run <address>` named a command in neither `[commands]` nor any app's `commands` binary.
    #[error(
        code = "CLI_035",
        message = "Unknown command '{name}'.{suggestion} Run `fun run --list` for all {count} addresses.",
        developer_message = "No `[commands]` entry and no `#[command]` addressed `{name}`",
        status = 404
    )]
    UnknownCommand {
        name: String,
        /// ``  Did you mean `<address>`? ``, or empty when nothing was close.
        suggestion: String,
        count: usize,
    },

    /// `fun run <namespace>:<name>` named a namespace several apps' `commands` binaries serve
    /// whole, without saying which app.
    #[error(
        code = "CLI_110",
        message = "Several apps serve `{namespace}:`: {apps}. Pass `--app <name>` to choose one.",
        status = 400
    )]
    NamespaceServedBySeveralApps {
        namespace: String,
        /// The comma-separated apps that serve it.
        apps: String,
    },

    /// A schema definition file for `fun authz schema-validate` could not be read.
    #[error(
        code = "CLI_037",
        message = "Cannot read schema file '{path}': {reason}",
        status = 400
    )]
    AuthzSchemaRead { path: String, reason: String },

    /// An authorization operation failed; forwards the `AUTHZ_0xx` code.
    #[error(transparent)]
    Authz(#[from] AuthzError),

    /// A `fun authz` `namespace:id` argument was not in the expected shape.
    #[error(
        code = "CLI_038",
        message = "Invalid {kind} '{value}': expected `namespace:id`{userset_hint}",
        status = 400
    )]
    InvalidReference {
        kind: &'static str,
        value: String,
        /// A `subject`-only hint about the `namespace:id#relation` userset form.
        userset_hint: &'static str,
    },

    /// The async runtime a `fun authz` RPC needs could not be created.
    #[error(
        code = "CLI_039",
        message = "Cannot start the async runtime: {reason}",
        status = 500
    )]
    AuthzRuntime { reason: String },

    /// The authorization service answered with an error rather than a decision.
    #[error(
        code = "CLI_040",
        message = "Authorization service error [{code}]: {message}",
        status = 502
    )]
    AuthzServiceError { code: String, message: String },

    /// An app has no binary for a role, as `<app>-<role>` or `<role>`.
    #[error(
        code = "CLI_041",
        message = "App `{app}` has no `{role}` binary: expected `src/bin/{role}.rs`, or a `[[bin]] name = \"{prefixed}\"` (or `\"{role}\"`) in {manifest}",
        status = 400
    )]
    AppBinMissing {
        app: String,
        role: String,
        /// The preferred, collision-free binary name.
        prefixed: String,
        manifest: String,
    },

    /// Two sources declared one `<namespace>:<name>`; refused rather than one shadowing the other.
    #[error(
        code = "CLI_049",
        message = "Two commands are addressed `{address}`: {first} and {second}. An address has one owner — rename one.",
        status = 400
    )]
    DuplicateCommandAddress {
        address: String,
        first: String,
        second: String,
    },

    /// A `[commands]` entry could not be read as a command.
    #[error(
        code = "CLI_050",
        message = "`[commands.{namespace}] {name}` in {path} {reason}",
        developer_message = "Each entry is `name = \"shell line\"` or `name = {{ run = \"…\", description = \"…\" }}`",
        status = 400
    )]
    ManifestCommandShape {
        path: String,
        namespace: String,
        name: String,
        reason: String,
    },

    /// A machine-readable answer could not be rendered.
    #[error(
        code = "CLI_051",
        message = "Could not serialise {what}: {reason}",
        status = 500
    )]
    Serialize { what: String, reason: String },

    /// A `fun authz` RPC could not reach the service; forwards the `NATS_0xx` code.
    #[error(transparent)]
    Nats(#[from] NatsError),

    /// A surface subset was named alongside more than one app.
    #[error(
        code = "CLI_042",
        message = "A surface subset applies to one app, but {apps} were named with [{surfaces}]: run one app with its surfaces, or the set without any",
        status = 400
    )]
    SurfaceSubsetNeedsOneApp { apps: String, surfaces: String },

    /// The development loop failed; forwards the `DEV_0xx` code.
    #[error(transparent)]
    Dev(#[from] fundamental_dev::DevError),
}

impl CliError {
    /// The [`Self::PromptFailed`] for `source`, the error a terminal prompt could not run with,
    /// which it keeps as its cause.
    pub(crate) fn prompt_failed(source: dialoguer::Error) -> Self {
        Self::PromptFailed {
            reason: format!("prompt failed: {source}"),
            source: Some(source),
        }
    }

    /// The [`Self::PromptFailed`] for a `select` that answered position `index`, outside its
    /// `choices` choices; it has no cause.
    pub(crate) fn answer_outside_choices(select: &str, index: usize, choices: usize) -> Self {
        Self::PromptFailed {
            reason: format!("the {select} answered {index}, outside its {choices} choices"),
            source: None,
        }
    }

    /// The [`Self::ScaffoldFilesExist`] naming each of `paths`, the files in a scaffold's way.
    pub(crate) fn scaffold_files_exist<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Self {
        let files = paths.into_iter().map(Path::to_path_buf).collect();
        Self::ScaffoldFilesExist { files }
    }

    /// The [`Self::FileIo`] for `source`, a failure reading or writing `path`, which it keeps
    /// as its cause.
    pub(crate) fn file_io(path: &Path, source: io::Error) -> Self {
        Self::FileIo {
            path: path.display().to_string(),
            source,
        }
    }

    /// The [`Self::CommandSpawn`] for `source`, the I/O error that kept the program `bin` from
    /// starting, which it keeps as its cause.
    pub(crate) fn command_spawn(bin: impl Into<String>, source: io::Error) -> Self {
        Self::CommandSpawn {
            bin: bin.into(),
            source,
        }
    }

    /// The [`Self::Json`] for `source`, the `serde_json` error on the file at `path`, which it
    /// keeps as its cause.
    pub(crate) fn json(path: &Path, source: serde_json::Error) -> Self {
        Self::Json {
            path: path.display().to_string(),
            source,
        }
    }

    /// The [`Self::TomlSyntax`] for `source`, the parser's error on the file at `path`, which
    /// it keeps as its cause.
    pub(crate) fn toml_syntax(path: &Path, source: TomlError) -> Self {
        Self::TomlSyntax {
            path: path.display().to_string(),
            source,
        }
    }
}

/// The [`CliError::ScaffoldFilesExist`] message for `files`, its verb and pronoun singular for
/// one file and plural for several.
fn scaffold_files_in_the_way(files: &[PathBuf]) -> String {
    let (exist, them) = match files {
        [_] => ("exists", "it"),
        _ => ("exist", "them"),
    };
    format!(
        "{} already {exist}; a scaffold never overwrites a file. Move {them} aside and run it again",
        joined(files)
    )
}

/// `paths` as one line, separated by commas, as an error message lists them.
fn joined(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use fundamental::build::BuildError;
    use serde_json::{Value, from_str};
    use toml_edit::DocumentMut;

    use super::*;

    /// The `dialoguer` error of a prompt run where no terminal is attached.
    fn no_terminal() -> dialoguer::Error {
        dialoguer::Error::IO(io::Error::new(
            io::ErrorKind::NotConnected,
            "not a terminal",
        ))
    }

    #[test]
    fn a_prompt_that_cannot_run_keeps_its_cause() {
        use std::error::Error as _;
        let err = CliError::prompt_failed(no_terminal());
        assert_eq!(err.error_code(), "CLI_003");
        let cause = err.source().expect("the prompt's error is its cause");
        assert!(
            matches!(
                cause.downcast_ref::<dialoguer::Error>(),
                Some(dialoguer::Error::IO(io)) if io.to_string() == "not a terminal"
            ),
            "{cause:?}"
        );
    }

    #[test]
    fn a_prompt_that_cannot_run_reads_as_before() {
        let err = CliError::prompt_failed(no_terminal());
        assert_eq!(err.http_status_code(), 400);
        assert_eq!(
            err.to_string(),
            "Prompt failed: prompt failed: IO error: not a terminal"
        );
    }

    #[test]
    fn an_unknown_database_lists_typeql_among_what_it_expects() {
        let err = CliError::InvalidDatabase {
            value: "duckdb".to_owned(),
        };
        assert_eq!(
            err.to_string(),
            "Unknown database 'duckdb'; expected none, sql, cql, or typeql"
        );
    }

    #[test]
    fn each_typedb_model_refusal_has_its_own_code_and_says_what_to_do() {
        let option = CliError::ModelOptionRefused {
            option: "--role".to_owned(),
            reason: "only a TypeDB relation has roles; pass `--db typeql`".to_owned(),
        };
        assert_eq!(option.error_code(), "CLI_113");
        assert_eq!(option.http_status_code(), 400);
        assert!(
            option
                .to_string()
                .starts_with("`--role` does not apply here")
        );

        let role = CliError::InvalidRole {
            spec: "employee".to_owned(),
            reason: "expected `name:Player`".to_owned(),
        };
        assert_eq!(role.error_code(), "CLI_114");
        assert_eq!(role.http_status_code(), 400);

        let player = CliError::UnknownPlayer {
            player: "Person".to_owned(),
            path: "domain/acme/src/models/person.rs".to_owned(),
            reason: "the file does not exist".to_owned(),
        };
        assert_eq!(player.error_code(), "CLI_115");
        assert_eq!(player.http_status_code(), 404);
        assert!(
            player
                .to_string()
                .contains("fun generate model Person --db typeql"),
            "{player}"
        );
    }

    #[test]
    fn an_answer_outside_the_choices_has_no_cause() {
        use std::error::Error as _;
        let err = CliError::answer_outside_choices("domain select", 2, 2);
        assert_eq!(err.error_code(), "CLI_003");
        assert!(err.source().is_none(), "{err:?}");
    }

    #[test]
    fn an_answer_outside_the_choices_is_a_client_error() {
        let err = CliError::answer_outside_choices("domain select", 2, 2);
        assert_eq!(err.http_status_code(), 400);
    }

    #[test]
    fn an_answer_outside_the_choices_names_the_select_and_the_position() {
        let err = CliError::answer_outside_choices("engine select", 5, 3);
        assert!(
            matches!(
                &err,
                CliError::PromptFailed { reason, source: None }
                    if reason == "the engine select answered 5, outside its 3 choices"
            ),
            "{err:?}"
        );
    }

    #[test]
    fn an_io_failure_keeps_its_cause() {
        use std::error::Error as _;
        let err = CliError::file_io(
            Path::new("domain/shop/src/lib.rs"),
            io::Error::new(io::ErrorKind::PermissionDenied, "denied"),
        );
        assert_eq!(err.error_code(), "CLI_102");
        assert_eq!(err.http_status_code(), 500);
        assert!(
            matches!(&err, CliError::FileIo { path, .. } if path == "domain/shop/src/lib.rs"),
            "{err:?}"
        );
        let cause = err.source().expect("the I/O error is its cause");
        assert_eq!(cause.to_string(), "denied");
    }

    #[test]
    fn a_program_that_cannot_start_keeps_its_cause() {
        use std::error::Error as _;
        let err = CliError::command_spawn(
            "wasm-pack",
            io::Error::new(io::ErrorKind::NotFound, "missing"),
        );
        assert_eq!(err.error_code(), "CLI_032");
        assert_eq!(err.http_status_code(), 500);
        assert!(
            matches!(&err, CliError::CommandSpawn { bin, .. } if bin == "wasm-pack"),
            "{err:?}"
        );
        let cause = err
            .source()
            .and_then(|cause| cause.downcast_ref::<io::Error>());
        assert!(
            cause.is_some_and(|cause| cause.kind() == io::ErrorKind::NotFound),
            "{err:?}"
        );
    }

    #[test]
    fn a_program_that_cannot_start_is_named_in_its_message() {
        let err = CliError::command_spawn(
            "cargo build",
            io::Error::new(io::ErrorKind::NotFound, "missing"),
        );
        assert_eq!(err.to_string(), "Could not start cargo build");
        assert_eq!(
            err.developer_message().as_deref(),
            Some("Failed to spawn `cargo build`: missing")
        );
    }

    #[test]
    fn a_seeder_that_cannot_start_keeps_its_code_and_cause() {
        use std::error::Error as _;
        let err = CliError::SeedSpawn {
            bin: "seed".to_owned(),
            source: io::Error::new(io::ErrorKind::NotFound, "missing"),
        };
        assert_eq!(err.error_code(), "CLI_005");
        assert_eq!(err.to_string(), "Could not start the seeder binary seed");
        assert!(
            err.source().is_some_and(|cause| cause.is::<io::Error>()),
            "{err:?}"
        );
    }

    #[test]
    fn a_migrator_that_cannot_start_keeps_its_code_and_cause() {
        use std::error::Error as _;
        let err = CliError::MigrateSpawn {
            bin: "migrate".to_owned(),
            source: io::Error::new(io::ErrorKind::NotFound, "missing"),
        };
        assert_eq!(err.error_code(), "CLI_017");
        assert_eq!(
            err.to_string(),
            "Could not start the migration binary migrate"
        );
        assert!(
            err.source().is_some_and(|cause| cause.is::<io::Error>()),
            "{err:?}"
        );
    }

    #[test]
    fn a_json_error_keeps_its_cause() {
        use std::error::Error as _;
        let source = from_str::<Value>("{not json").unwrap_err();
        let err = CliError::json(Path::new("pkg/package.json"), source);
        assert_eq!(err.error_code(), "CLI_104");
        assert_eq!(err.http_status_code(), 500);
        assert!(
            matches!(&err, CliError::Json { path, .. } if path == "pkg/package.json"),
            "{err:?}"
        );
        assert!(err.source().is_some(), "{err:?}");
    }

    #[test]
    fn a_build_error_forwards_its_code_and_cause() {
        use std::error::Error as _;
        let build = BuildError::Io {
            path: "apps/web/migrations".into(),
            source: io::Error::new(io::ErrorKind::PermissionDenied, "denied"),
        };
        let err = CliError::from(build);
        assert!(matches!(err, CliError::Build(_)), "{err:?}");
        assert_eq!(err.error_code(), "BUILD_001");
        assert!(err.source().is_some(), "{err:?}");
    }

    #[test]
    fn a_tailwind_file_error_forwards_its_code_and_cause() {
        use std::error::Error as _;
        let build = BuildError::TailwindIo {
            path: "/tmp/fundamental-tailwind-1-0/output.css".into(),
            source: io::Error::new(io::ErrorKind::NotFound, "missing"),
        };
        let err = CliError::from(build);
        assert!(matches!(err, CliError::Build(_)), "{err:?}");
        assert_eq!(err.error_code(), "BUILD_041");
        assert_eq!(err.http_status_code(), 500);
        let cause = err
            .source()
            .and_then(|build| build.source())
            .and_then(|source| source.downcast_ref::<io::Error>());
        assert!(
            cause.is_some_and(|source| source.kind() == io::ErrorKind::NotFound),
            "the chain carries the io::Error: {err:?}"
        );
    }

    fn tailwind_spawn_error() -> CliError {
        CliError::from(BuildError::TailwindSpawn {
            program: "curl".into(),
            source: io::Error::new(io::ErrorKind::NotFound, "not found"),
        })
    }

    #[test]
    fn a_tailwind_program_that_cannot_start_forwards_its_code() {
        let err = tailwind_spawn_error();
        assert!(matches!(err, CliError::Build(_)), "{err:?}");
        assert_eq!(err.error_code(), "BUILD_042");
        assert_eq!(err.http_status_code(), 500);
    }

    #[test]
    fn a_tailwind_program_that_cannot_start_keeps_its_io_error_cause() {
        use std::error::Error as _;
        let err = tailwind_spawn_error();
        let cause = err
            .source()
            .and_then(|build| build.source())
            .and_then(|source| source.downcast_ref::<io::Error>());
        assert!(
            cause.is_some_and(|source| source.kind() == io::ErrorKind::NotFound),
            "the chain carries the io::Error: {err:?}"
        );
    }

    #[test]
    fn a_tailwind_program_that_cannot_start_names_it_in_the_message() {
        let message = tailwind_spawn_error().to_string();
        assert!(message.contains("curl"), "{message}");
    }

    #[test]
    fn a_toml_syntax_error_keeps_its_cause() {
        use std::error::Error as _;
        let source = "not = [toml".parse::<DocumentMut>().unwrap_err();
        let err = CliError::toml_syntax(Path::new("Cargo.toml"), source);
        assert_eq!(err.error_code(), "CLI_103");
        assert_eq!(err.http_status_code(), 500);
        assert!(err.source().is_some(), "{err:?}");
    }
    use fundamental::config::{EnvironmentOrigin, resolve_environment};
    use fundamental::core::{BuildProfile, Environment};
    use fundamental::seed::guard_environment;

    #[test]
    fn a_refused_environment_forwards_its_seed_code_transparently() {
        let production = resolve_environment(
            EnvironmentOrigin::Chosen {
                environment: Environment::Production,
                name: None,
            },
            None,
            BuildProfile::Debug,
        )
        .expect("a chosen environment resolves");
        let seed_err = guard_environment(&production, false).expect_err("production is refused");
        let cli_err: CliError = seed_err.into();
        assert!(matches!(cli_err, CliError::Seed(_)));
        assert_eq!(cli_err.error_code(), "SEED_003");
        assert_eq!(cli_err.http_status_code(), 403);
    }

    #[test]
    fn seed_failure_carries_the_exit_code() {
        let err = CliError::SeedFailed { code: 42 };
        assert_eq!(err.error_code(), "CLI_006");
        assert!(err.to_string().contains("42"));
    }

    #[test]
    fn runs_alone_names_the_surface_and_the_solo_command() {
        let err = CliError::SurfaceRunsAlone {
            app: "desk".to_owned(),
            surface: "native".to_owned(),
        };
        assert_eq!(err.error_code(), "CLI_029");
        assert_eq!(err.http_status_code(), 400);
        let message = err.to_string();
        assert!(message.contains("fun dev desk native"), "{message}");
        assert!(message.contains("its own app process"), "{message}");
    }

    #[test]
    fn internal_errors_carry_a_stable_code_and_name_the_invariant() {
        let err = CliError::Internal {
            detail: "surface arm reached after its guard".to_owned(),
        };
        assert_eq!(err.error_code(), "CLI_031");
        assert_eq!(err.http_status_code(), 500);
        assert!(err.to_string().contains("surface arm reached"));
        assert!(err.to_string().contains("bug in fun"));
    }

    #[test]
    fn command_failure_carries_the_exit_code() {
        let err = CliError::CommandFailed { code: 3 };
        assert_eq!(err.error_code(), "CLI_033");
        assert_eq!(err.http_status_code(), 500);
        assert!(err.to_string().contains('3'));
    }

    #[test]
    fn unknown_command_carries_the_near_match() {
        let err = CliError::UnknownCommand {
            name: "bootstrap-keys".to_owned(),
            suggestion: " Did you mean `bootstrap:keys`?".to_owned(),
            count: 90,
        };
        assert_eq!(err.error_code(), "CLI_035");
        assert_eq!(err.http_status_code(), 404);
        assert!(err.to_string().contains("bootstrap:keys"));
        assert!(err.to_string().contains("90"));
    }

    #[test]
    fn unknown_command_says_nothing_extra_when_nothing_is_close() {
        let err = CliError::UnknownCommand {
            name: "aircraft-carrier".to_owned(),
            suggestion: String::new(),
            count: 90,
        };
        assert!(!err.to_string().contains("Did you mean"));
    }

    #[test]
    fn a_duplicate_address_names_both_sides() {
        let err = CliError::DuplicateCommandAddress {
            address: "bootstrap:seed".to_owned(),
            first: "fun.toml".to_owned(),
            second: "apps/layer0/src/bin/commands/bootstrap_seed.rs".to_owned(),
        };
        assert_eq!(err.error_code(), "CLI_049");
        assert_eq!(err.http_status_code(), 400);
        assert!(err.to_string().contains("fun.toml"));
        assert!(err.to_string().contains("bootstrap_seed.rs"));
    }

    #[test]
    fn a_malformed_manifest_command_names_its_address_and_file() {
        let err = CliError::ManifestCommandShape {
            path: "fun.toml".to_owned(),
            namespace: "gate".to_owned(),
            name: "docs".to_owned(),
            reason: "has no `run` string".to_owned(),
        };
        assert_eq!(err.error_code(), "CLI_050");
        assert_eq!(err.http_status_code(), 400);
        assert!(err.to_string().contains("gate"));
        assert!(err.to_string().contains("docs"));
    }

    #[test]
    fn an_existing_domain_is_a_conflict_naming_what_was_found() {
        let err = CliError::DomainExists {
            name: "shared".to_owned(),
            found: ExistingDomain::Directory {
                dir: "domain/shared".to_owned(),
            },
        };
        assert_eq!(err.error_code(), "CLI_092");
        assert_eq!(err.http_status_code(), 409);
        assert!(err.to_string().contains("domain/shared/ is there"));
    }

    #[test]
    fn one_scaffold_file_in_the_way_is_a_conflict_named_in_the_singular() {
        let err = CliError::scaffold_files_exist([Path::new("apps/billing/Cargo.toml")]);
        assert_eq!(err.error_code(), "CLI_105");
        assert_eq!(err.http_status_code(), 409);
        assert_eq!(
            err.to_string(),
            "apps/billing/Cargo.toml already exists; a scaffold never overwrites a file. \
             Move it aside and run it again"
        );
    }

    #[test]
    fn several_scaffold_files_in_the_way_are_a_conflict_named_in_the_plural() {
        let err = CliError::scaffold_files_exist([Path::new("fun.toml"), Path::new("README.md")]);
        assert_eq!(err.error_code(), "CLI_105");
        assert_eq!(err.http_status_code(), 409);
        assert_eq!(
            err.to_string(),
            "fun.toml, README.md already exist; a scaffold never overwrites a file. \
             Move them aside and run it again"
        );
    }

    #[test]
    fn an_existing_authz_module_is_a_conflict_naming_the_file_and_what_to_do() {
        let err = CliError::AuthzModuleExists {
            path: "apps/main/src/authz.rs".to_owned(),
        };
        assert_eq!(err.error_code(), "CLI_097");
        assert_eq!(err.http_status_code(), 409);
        let message = err.to_string();
        assert!(
            message.contains("apps/main/src/authz.rs already exists")
                && message.contains("fun generate namespace <name> --app <app>"),
            "{message}"
        );
    }

    #[test]
    fn a_single_domain_layout_is_a_conflict_that_explains_the_manual_move() {
        let err = CliError::SingleDomainLayout {
            package: "domain".to_owned(),
        };
        assert_eq!(err.error_code(), "CLI_093");
        assert_eq!(err.http_status_code(), 409);
        let message = err.to_string();
        assert!(
            message.contains("move `domain/` to `domain/<name>/`"),
            "{message}"
        );
        assert!(
            message.contains("domain_<name> = { workspace = true }"),
            "{message}"
        );
    }
}
