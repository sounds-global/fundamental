//! [`CommandIndex`]: every address in a project, read without building anything.

use std::collections::BTreeMap;
use std::fs::{read_dir, read_to_string};
use std::path::{Path, PathBuf};

use fundamental::CommandAddress;
use syn::parse::{ParseStream, Parser as _};
use syn::punctuated::Punctuated;
use syn::{Expr, File, Ident, Item, ItemFn, LitStr, Macro, Token, bracketed, parse_file};
use tracing::{debug, instrument};

use crate::CliError;
use crate::helpers::{CommandEntry, CommandSource, Manifest, NamespaceCommand, Project};

/// Every command a project can run, keyed by address, read from sources so listing builds nothing.
///
/// `fun run --list --verify` checks it against each binary's own `--list`.
#[derive(Debug, Default)]
pub(crate) struct CommandIndex {
    entries: BTreeMap<String, CommandEntry>,
    /// The namespaces an app's `commands` binary serves whole, in app then source order.
    namespaces: Vec<NamespaceCommand>,
}

impl CommandIndex {
    /// Builds the index from the manifest's `[commands]` and every app's `#[command]`s.
    ///
    /// # Errors
    /// [`CliError::ManifestCommandShape`] for an unreadable entry, [`CliError::DuplicateCommandAddress`]
    /// when two sources claim one address, [`CliError::FileIo`] when an app's command sources or
    /// their directory cannot be read.
    #[instrument(skip_all, fields(root = %project.root().display()))]
    #[expect(clippy::cognitive_complexity, reason = "readability baseline")]
    pub(crate) fn build(project: &Project, manifest: &Manifest) -> Result<Self, CliError> {
        let mut index = Self::default();

        for script in manifest.commands()? {
            let address = CommandAddress::new(&script.namespace, &script.name)
                .expect("the manifest reader validated both halves");
            index.insert(CommandEntry {
                address,
                description: script.description,
                source: CommandSource::Script {
                    declared_in: fundamental_manifest::Manifest::FILE.to_owned(),
                    run: script.run,
                },
            })?;
        }

        for app in project.apps_with_commands() {
            let scanned = scan_app(project.root(), &app)?;
            for entry in scanned.commands {
                index.insert(entry)?;
            }
            index.namespaces.extend(scanned.namespaces);
        }

        debug!(
            addresses = index.entries.len(),
            namespaces = index.namespaces.len(),
            "built the command index"
        );
        Ok(index)
    }

    fn insert(&mut self, entry: CommandEntry) -> Result<(), CliError> {
        let address = entry.address_string();
        if let Some(existing) = self.entries.get(&address) {
            return Err(CliError::DuplicateCommandAddress {
                address,
                first: existing.source.to_string(),
                second: entry.source.to_string(),
            });
        }
        self.entries.insert(address, entry);
        Ok(())
    }

    pub(crate) fn get(&self, address: &str) -> Option<&CommandEntry> {
        self.entries.get(address)
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = &CommandEntry> {
        self.entries.values()
    }

    /// How many addresses the project lists: each command, and each namespace served whole.
    pub(crate) fn len(&self) -> usize {
        self.entries.len() + self.namespaces.len()
    }

    pub(crate) fn by_namespace(&self) -> BTreeMap<&str, Vec<&CommandEntry>> {
        let mut grouped: BTreeMap<&str, Vec<&CommandEntry>> = BTreeMap::new();
        for entry in self.entries.values() {
            grouped
                .entry(entry.address.namespace())
                .or_default()
                .push(entry);
        }
        grouped
    }

    /// The namespaces an app's `commands` binary serves whole.
    pub(crate) fn namespaces(&self) -> impl Iterator<Item = &NamespaceCommand> {
        self.namespaces.iter()
    }

    /// The apps' commands that serve `namespace` whole, one for each app that lists one.
    pub(crate) fn serving(&self, namespace: &str) -> Vec<&NamespaceCommand> {
        self.namespaces
            .iter()
            .filter(|served| served.namespace == namespace)
            .collect()
    }

    /// The addresses declared by `app`'s `commands` binary, sorted, for the drift gate: each
    /// `#[command]`, and `<namespace>:*` for each namespace it serves whole.
    pub(crate) fn addresses_for_app(&self, app: &str) -> Vec<String> {
        let mut addresses: Vec<String> = self
            .entries
            .values()
            .filter(|e| e.source.app() == Some(app))
            .map(CommandEntry::address_string)
            .chain(
                self.namespaces
                    .iter()
                    .filter(|served| served.app == app)
                    .map(NamespaceCommand::address),
            )
            .collect();
        addresses.sort_unstable();
        addresses
    }

    /// The address closest to `requested`, within a third of its length.
    pub(crate) fn nearest(&self, requested: &str) -> Option<&str> {
        let budget = (requested.chars().count() / 3).max(1);
        self.entries
            .keys()
            .map(|address| (edit_distance(requested, address), address))
            .filter(|(distance, _)| *distance <= budget)
            .min_by_key(|(distance, address)| (*distance, address.len()))
            .map(|(_, address)| address.as_str())
    }
}

/// What an app's command sources declare: its `#[command]`s, and the namespaces its
/// `commands_main!` serves whole.
#[derive(Debug, Default)]
struct Scanned {
    commands: Vec<CommandEntry>,
    namespaces: Vec<NamespaceCommand>,
}

/// The commands of `app`: its `src/bin/commands.rs` and every `.rs` file in
/// `src/bin/commands/`, in path order.
///
/// # Errors
/// [`CliError::FileIo`] naming the `commands` directory when it or one of its entries cannot be
/// listed, or naming a source file that cannot be read.
#[instrument(level = "debug", skip(root), fields(root = %root.display()))]
fn scan_app(root: &Path, app: &str) -> Result<Scanned, CliError> {
    let bin = root.join("apps").join(app).join("src").join("bin");
    let mut sources = Vec::new();
    let single = bin.join("commands.rs");
    if single.is_file() {
        sources.push(single);
    }
    let directory = bin.join("commands");
    if directory.is_dir() {
        let mut listing = Vec::new();
        for entry in read_dir(&directory).map_err(|e| CliError::file_io(&directory, e))? {
            let path = entry.map_err(|e| CliError::file_io(&directory, e))?.path();
            if path.extension().is_some_and(|ext| ext == "rs") {
                listing.push(path);
            }
        }
        listing.sort();
        sources.extend(listing);
    }

    let mut scanned = Scanned::default();
    for path in sources {
        let file = scan_file(root, app, &path)?;
        scanned.commands.extend(file.commands);
        scanned.namespaces.extend(file.namespaces);
    }
    Ok(scanned)
}

/// The `#[command]`s declared in the source file at `path`, one of `app`'s, and the namespaces
/// its `commands_main!` serves whole; a file that does not parse, or a `#[command]` or a
/// `commands_main!` it cannot read, is skipped with a `debug` event.
///
/// # Errors
/// [`CliError::FileIo`] naming `path` when the file cannot be read.
#[instrument(level = "debug", skip(root), fields(path = %path.display()))]
fn scan_file(root: &Path, app: &str, path: &PathBuf) -> Result<Scanned, CliError> {
    let Some(file) = parsed_source(path)? else {
        return Ok(Scanned::default());
    };
    let declared_in = path
        .strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string();

    let mut entries = Vec::new();
    let mut namespaces = Vec::new();
    for item in file.items {
        match item {
            Item::Fn(function) => {
                entries.extend(declared_command(&function, app, &declared_in));
            }
            Item::Macro(invocation) => {
                namespaces.extend(served_namespaces(&invocation.mac, app, &declared_in));
            }
            _ => {}
        }
    }
    Ok(Scanned {
        commands: entries,
        namespaces,
    })
}

/// The source file at `path`, parsed; `None`, with a `debug` event, for one that does not parse.
///
/// # Errors
/// [`CliError::FileIo`] naming `path` when the file cannot be read.
fn parsed_source(path: &PathBuf) -> Result<Option<File>, CliError> {
    let text = read_to_string(path).map_err(|e| CliError::file_io(path, e))?;
    // An unparseable file is cargo's to report; listing must not fail on unrelated mid-edit sources.
    let Ok(file) = parse_file(&text) else {
        debug!(path = %path.display(), "skipped a file that does not parse");
        return Ok(None);
    };
    Ok(Some(file))
}

/// The command `function` declares with `#[command]`, one of `app`'s in the file `declared_in`.
/// `None` for a function that is no command, or one whose `#[command]` cannot be read, which
/// is skipped with a `debug` event.
#[expect(clippy::cognitive_complexity, reason = "readability baseline")]
fn declared_command(function: &ItemFn, app: &str, declared_in: &str) -> Option<CommandEntry> {
    let attribute = function
        .attrs
        .iter()
        .find(|a| a.path().is_ident("command"))?;
    let mut namespace: Option<String> = None;
    let mut name: Option<String> = None;
    let mut description: Option<String> = None;
    // Skipped rather than refused: the compiler reports it better, and the drift gate proves agreement.
    let parsed = attribute.parse_nested_meta(|meta| {
        let target = if meta.path.is_ident("namespace") {
            &mut namespace
        } else if meta.path.is_ident("name") {
            &mut name
        } else if meta.path.is_ident("description") {
            &mut description
        } else {
            return Ok(());
        };
        let literal: LitStr = meta.value()?.parse()?;
        *target = Some(literal.value());
        Ok(())
    });
    if parsed.is_err() {
        debug!(path = %declared_in, "skipped an unparsable #[command] attribute");
        return None;
    }

    let Some(namespace) = namespace else {
        debug!(path = %declared_in, "skipped a #[command] with no namespace");
        return None;
    };
    // The same fallback the macro applies.
    let name = name.unwrap_or_else(|| function.sig.ident.to_string().replace('_', "-"));
    let Ok(address) = CommandAddress::new(&namespace, &name) else {
        debug!(path = %declared_in, "skipped a #[command] whose address is not legal");
        return None;
    };
    Some(CommandEntry {
        address,
        description,
        source: CommandSource::Rust {
            app: app.to_owned(),
            declared_in: declared_in.to_owned(),
        },
    })
}

/// The namespaces a `commands_main!` invocation serves whole: one for each framework command
/// in its `commands` list that serves a namespace. Any other macro serves none.
fn served_namespaces(invocation: &Macro, app: &str, declared_in: &str) -> Vec<NamespaceCommand> {
    let is_commands_main = invocation
        .path
        .segments
        .last()
        .is_some_and(|segment| segment.ident == "commands_main");
    if !is_commands_main {
        return Vec::new();
    }
    // Skipped rather than refused: the compiler reports it better, and the drift gate proves agreement.
    let Ok(listed) = listed_commands.parse2(invocation.tokens.clone()) else {
        debug!(path = %declared_in, "skipped an unparsable commands_main!");
        return Vec::new();
    };
    listed
        .iter()
        .filter_map(|path| {
            let segments: Vec<String> = path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect();
            NamespaceCommand::listed_as(&segments, app, declared_in)
        })
        .collect()
}

/// The paths in the `commands = [..]` list of a `commands_main!` invocation.
fn listed_commands(input: ParseStream<'_>) -> syn::Result<Vec<syn::Path>> {
    let mut listed = Vec::new();
    while !input.is_empty() {
        let key: Ident = input.parse()?;
        input.parse::<Token![=]>()?;
        if key == "commands" {
            let content;
            bracketed!(content in input);
            listed.extend(Punctuated::<syn::Path, Token![,]>::parse_terminated(
                &content,
            )?);
        } else {
            input.parse::<Expr>()?;
        }
        if input.peek(Token![,]) {
            input.parse::<Token![,]>()?;
        } else {
            break;
        }
    }
    Ok(listed)
}

fn edit_distance(left: &str, right: &str) -> usize {
    let right_chars: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right_chars.len()).collect();
    let mut current = vec![0; right_chars.len() + 1];
    for (i, l) in left.chars().enumerate() {
        current[0] = i + 1;
        for (j, r) in right_chars.iter().enumerate() {
            let substitution = previous[j] + usize::from(l != *r);
            current[j + 1] = substitution.min(previous[j + 1] + 1).min(current[j] + 1);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right_chars.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn project(manifest_text: &str, app: Option<(&str, &str)>) -> (TempDir, Project, Manifest) {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join("fun.toml"), manifest_text).unwrap();
        if let Some((name, source)) = app {
            let dir = tmp
                .path()
                .join("apps")
                .join(name)
                .join("src")
                .join("bin")
                .join("commands");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("main.rs"), "fn main() {}").unwrap();
            fs::write(dir.join("thing.rs"), source).unwrap();
        }
        let project = Project::discover_from(tmp.path()).unwrap();
        let manifest = Manifest::load(&project.manifest_path()).unwrap();
        (tmp, project, manifest)
    }

    #[test]
    fn an_empty_project_has_no_addresses() {
        let (_t, p, m) = project("[project]\n", None);
        let index = CommandIndex::build(&p, &m).expect("builds");
        assert_eq!(index.len(), 0);
    }

    #[test]
    fn a_namespace_sub_table_becomes_addresses() {
        let (_t, p, m) = project(
            "[project]\n[commands.gate]\ndocs = \"scripts/docs-check.sh\"\n\
             layering = { run = \"scripts/layering-check.sh\", description = \"edges\" }\n",
            None,
        );
        let index = CommandIndex::build(&p, &m).expect("builds");
        assert_eq!(index.len(), 2);
        assert_eq!(
            index.get("gate:layering").unwrap().description.as_deref(),
            Some("edges")
        );
        assert_eq!(index.get("gate:docs").unwrap().source.app(), None);
    }

    #[test]
    fn an_entry_with_no_namespace_is_refused_rather_than_skipped() {
        let (_t, p, m) = project("[project]\n[commands]\nlint = \"cargo clippy\"\n", None);
        let err = CommandIndex::build(&p, &m).expect_err("a command belongs to a namespace");
        assert!(
            matches!(err, CliError::ManifestCommandShape { .. }),
            "{err:?}"
        );
    }

    #[test]
    fn a_table_without_a_run_key_is_refused_rather_than_skipped() {
        let (_t, p, m) = project(
            "[project]\n[commands.gate]\ndocs = { description = \"no run line\" }\n",
            None,
        );
        let err = CommandIndex::build(&p, &m).expect_err("no run key");
        match err {
            CliError::ManifestCommandShape { name, reason, .. } => {
                assert_eq!(name, "docs");
                assert!(reason.contains("run"), "{reason}");
            }
            other => panic!("expected ManifestCommandShape, got {other:?}"),
        }
    }

    #[test]
    fn rust_commands_are_read_from_the_sources() {
        let source = r#"
            #[command(
                namespace = "mint",
                name = "operator-token",
                description = "Mint a scoped bearer"
            )]
            pub(crate) async fn mint_operator_token(_ctx: &Cli, args: CommandArgs) -> Result<(), CommandError> { Ok(()) }

            /// Not a command.
            fn helper() {}
        "#;
        let (_t, p, m) = project("[project]\n", Some(("layer0", source)));
        let index = CommandIndex::build(&p, &m).expect("builds");
        assert_eq!(index.len(), 1);
        let entry = index.get("mint:operator-token").expect("scanned");
        assert_eq!(entry.description.as_deref(), Some("Mint a scoped bearer"));
        assert_eq!(entry.source.app(), Some("layer0"));
        assert_eq!(
            index.addresses_for_app("layer0"),
            vec!["mint:operator-token"]
        );
    }

    const JOBS_MAIN: &str = r"
        struct Commands;

        fundamental::commands_main! {
            context = Commands::connect().await,
            commands = [hello, fundamental::jobs::jobs],
        }
    ";

    #[test]
    fn a_framework_command_listed_in_commands_main_serves_its_namespace() {
        let (_t, p, m) = project("[project]\n", Some(("worker", JOBS_MAIN)));
        let index = CommandIndex::build(&p, &m).expect("builds");

        let serving = index.serving("jobs");
        assert_eq!(serving.len(), 1);
        assert_eq!(serving[0].app, "worker");
        assert_eq!(
            serving[0].declared_in,
            "apps/worker/src/bin/commands/thing.rs"
        );
        assert!(index.get("jobs:lapse_hold").is_none(), "no address per job");
        assert!(index.serving("inbox").is_empty());
    }

    #[test]
    fn a_served_namespace_is_one_address_of_its_app_for_the_drift_gate() {
        let source = format!(
            "{JOBS_MAIN}\n#[command(namespace = \"app\")]\nasync fn hello(_c: &Commands, _a: CommandArgs) -> Result<(), CommandError> {{ Ok(()) }}"
        );
        let (_t, p, m) = project("[project]\n", Some(("worker", &source)));
        let index = CommandIndex::build(&p, &m).expect("builds");

        assert_eq!(index.addresses_for_app("worker"), ["app:hello", "jobs:*"]);
        assert_eq!(index.len(), 2);
    }

    #[test]
    fn a_commands_main_listing_only_the_apps_own_commands_serves_no_namespace() {
        let source = "commands_main! { context = Commands, commands = [hello, jobs] }";
        let (_t, p, m) = project("[project]\n", Some(("worker", source)));
        let index = CommandIndex::build(&p, &m).expect("builds");
        assert_eq!(index.namespaces().count(), 0);
    }

    #[test]
    fn a_commands_main_that_does_not_parse_is_skipped() {
        let source = "commands_main! { context = , commands = [fundamental::jobs::jobs] }";
        let (_t, p, m) = project("[project]\n", Some(("worker", source)));
        let index = CommandIndex::build(&p, &m).expect("builds");
        assert_eq!(index.namespaces().count(), 0);
    }

    #[test]
    fn an_unreadable_command_source_is_a_file_io_error_naming_it() {
        use crate::helpers::assert_file_io;
        let (tmp, p, m) = project("[project]\n", Some(("layer0", "")));
        let unreadable = tmp.path().join("apps/layer0/src/bin/commands/broken.rs");
        fs::create_dir(&unreadable).unwrap();
        let err = CommandIndex::build(&p, &m).expect_err("a directory cannot be read as a source");
        assert_file_io(&err, &unreadable);
    }

    #[test]
    fn a_defaulted_name_is_the_kebab_case_identifier() {
        let source = r#"
            #[command(namespace = "mint")]
            pub async fn operator_token(_ctx: &Cli) -> Result<(), CommandError> { Ok(()) }
        "#;
        let (_t, p, m) = project("[project]\n", Some(("layer0", source)));
        let index = CommandIndex::build(&p, &m).expect("builds");
        assert!(index.get("mint:operator-token").is_some(), "{index:?}");
    }

    #[test]
    fn a_script_and_a_command_cannot_share_an_address() {
        // A script shadowing a Rust command of its own name, whose line invokes that name, recurses forever.
        let source = r#"
            #[command(namespace = "bootstrap", name = "seed")]
            pub async fn seed(_ctx: &Cli) -> Result<(), CommandError> { Ok(()) }
        "#;
        let (_t, p, m) = project(
            "[project]\n[commands.bootstrap]\nseed = \"fun run bootstrap:seed\"\n",
            Some(("layer0", source)),
        );
        let err = CommandIndex::build(&p, &m).expect_err("one address, one owner");
        match err {
            CliError::DuplicateCommandAddress { address, .. } => {
                assert_eq!(address, "bootstrap:seed");
            }
            other => panic!("expected DuplicateCommandAddress, got {other:?}"),
        }
    }

    #[test]
    fn one_name_in_two_namespaces_is_not_a_collision() {
        let (_t, p, m) = project(
            "[project]\n[commands.business]\nsession-keys = \"a\"\n\
             [commands.holder]\nsession-keys = \"b\"\n",
            None,
        );
        let index = CommandIndex::build(&p, &m).expect("distinct addresses");
        assert_eq!(index.len(), 2);
    }

    #[test]
    fn a_former_flat_name_suggests_its_address() {
        let (_t, p, m) = project(
            "[project]\n[commands.bootstrap]\nkeys = \"a\"\nseed = \"b\"\n",
            None,
        );
        let index = CommandIndex::build(&p, &m).expect("builds");
        assert_eq!(index.nearest("bootstrap-keys"), Some("bootstrap:keys"));
        assert_eq!(index.nearest("bootstrap-seed"), Some("bootstrap:seed"));
    }

    #[test]
    fn something_unrelated_suggests_nothing() {
        let (_t, p, m) = project("[project]\n[commands.bootstrap]\nkeys = \"a\"\n", None);
        assert_eq!(index_of(&p, &m).nearest("deploy:aircraft-carrier"), None);
    }

    fn index_of(p: &Project, m: &Manifest) -> CommandIndex {
        CommandIndex::build(p, m).expect("builds")
    }

    #[test]
    fn grouping_is_by_namespace_and_sorted() {
        let (_t, p, m) = project(
            "[project]\n[commands.gate]\ndocs = \"a\"\nalerts = \"b\"\n[commands.deploy]\nci = \"c\"\n",
            None,
        );
        let index = CommandIndex::build(&p, &m).expect("builds");
        let grouped = index.by_namespace();
        assert_eq!(
            grouped.keys().copied().collect::<Vec<_>>(),
            vec!["deploy", "gate"]
        );
        assert_eq!(
            grouped["gate"]
                .iter()
                .map(|e| e.address.name())
                .collect::<Vec<_>>(),
            vec!["alerts", "docs"]
        );
    }

    #[test]
    fn edit_distance_counts_single_edits() {
        assert_eq!(edit_distance("", ""), 0);
        assert_eq!(edit_distance("abc", "abc"), 0);
        assert_eq!(edit_distance("bootstrap-keys", "bootstrap:keys"), 1);
        assert_eq!(edit_distance("", "abc"), 3);
    }
}
