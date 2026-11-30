//! The top-level [`clap`] parser for the `fun` tool, and its dispatch.

use clap::{ArgMatches, CommandFactory, FromArgMatches, Parser};
use tracing::{error, info_span};

use fundamental::core::env::EnvVars;
use fundamental::core::error::Error as _;

use crate::helpers::Project;
use crate::{CliResult, Command, context::CommandContext};

#[derive(Debug, Parser)]
#[command(
    name = "Fundamental",
    author = "Angelo Fornerino <angelo@sounds.global>",
    version = crate::version::VERSION,
    about = "A Rust framework for building secure, multi-surface applications",
    propagate_version = true
)]
/// Top-level command-line interface for the `fun` tool.
pub struct Cli {
    /// Enable verbose output
    #[arg(short, long, global = true)]
    pub verbose: bool,

    /// Suppress all output except errors
    #[arg(short, long, global = true)]
    pub quiet: bool,

    #[command(subcommand)]
    pub command: Command,
}

impl Cli {
    /// Parse the process's command line as [`Parser::parse`] does, with the verb it named
    /// (`migrate verify`), for [`Cli::run`] to log under.
    ///
    /// On a command line it refuses, it prints clap's usage message and exits, as
    /// [`Parser::parse`] does.
    pub fn parse_with_verb() -> (Self, String) {
        Self::parsed(&Self::command().get_matches()).unwrap_or_else(|error| error.exit())
    }

    /// The parsed command line `matches` holds, with the verb it named.
    ///
    /// # Errors
    /// clap's error, formatted for the `fun` command, when `matches` is not a [`Cli`].
    fn parsed(matches: &ArgMatches) -> Result<(Self, String), clap::Error> {
        let cli =
            Self::from_arg_matches(matches).map_err(|error| error.format(&mut Self::command()))?;
        Ok((cli, verb_of(matches)))
    }

    /// Dispatch to the selected subcommand's handler, inside one span for the command, and log
    /// its error once.
    ///
    /// The `command` span carries `verb` and the parsed arguments as `command`, so the error event
    /// keeps the command's inputs after the command's own span has closed. A returned error is
    /// logged here at `error!`, with its code and its whole source chain, and nowhere else: a
    /// command's own span carries no `err`. No argument type holds a secret; one that ever does
    /// is held in `SecretString`, which redacts on `Debug`.
    ///
    /// # Errors
    /// The command's [`CliError`](crate::CliError), for `main` to report and exit on.
    pub fn run(self, verb: &str) -> CliResult<()> {
        let span = info_span!("command", verb, command = ?self.command);
        let _entered = span.enter();
        self.dispatch().inspect_err(|error| {
            error!(code = error.error_code(), error = ?error, "the command failed");
        })
    }

    /// Build the shared [`CommandContext`] and run the selected subcommand's handler.
    fn dispatch(self) -> CliResult<()> {
        let ctx = CommandContext::new(self.quiet);

        match self.command {
            Command::New(args) => crate::commands::new::run(args, ctx),
            Command::Add(args) => crate::commands::add::run(args, ctx),
            Command::Generate(args) => crate::commands::generate::run(args, ctx),
            Command::Migrate(args) => crate::commands::migrate::run(args, ctx),
            Command::Seed(args) => {
                crate::commands::seed::run(args, &EnvVars::process(), Project::discover, ctx)
            }
            Command::Run(args) => crate::commands::run::run(args, ctx),
            Command::Manifest(args) => crate::commands::manifest::run(args, ctx),
            Command::Test(args) => crate::commands::test::run(args, ctx),
            Command::Bench(args) => crate::commands::bench::run(args, ctx),
            Command::Local(args) => crate::commands::local::run(args, ctx),
            Command::Build(args) => crate::commands::build::run(args, &ctx),
            Command::Package(args) => crate::commands::package::run(args, &ctx),
            Command::Dev(args) => crate::commands::dev::run(args, ctx),
            Command::Authz(args) => crate::commands::authz::run(args, ctx),
            Command::Keys(args) => crate::commands::keys::run(&args, &ctx),
            Command::Messages(args) => crate::commands::messages::run(args, ctx),
            Command::External(words) => crate::commands::external::run(words),
        }
    }
}

/// The subcommand words `matches` names, outermost first: `migrate verify`.
fn verb_of(matches: &ArgMatches) -> String {
    let mut words = Vec::new();
    let mut at = matches;
    while let Some((name, sub)) = at.subcommand() {
        words.push(name);
        at = sub;
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::panic::catch_unwind;

    use clap::{Command as ClapCommand, CommandFactory};
    use fundamental::core::error::Error as _;
    use tempfile::TempDir;

    use super::*;
    use crate::CliError;
    use crate::helpers::logged;

    fn parsed(argv: &[&str]) -> (Cli, String) {
        let matches = Cli::command()
            .try_get_matches_from(argv)
            .expect("the command line parses");
        Cli::parsed(&matches).expect("the command line parses")
    }

    fn error_lines(logs: &str) -> Vec<&str> {
        logs.lines()
            .filter(|line| line.contains(" ERROR "))
            .collect()
    }

    /// The index of the one error event among `lines`.
    fn only_error(lines: &[&str], logs: &str) -> usize {
        let errors: Vec<usize> = (0..lines.len())
            .filter(|at| lines[*at].contains(" ERROR "))
            .collect();
        assert_eq!(errors.len(), 1, "{logs}");
        errors[0]
    }

    #[test]
    fn the_verb_is_every_subcommand_word_the_command_line_named() {
        assert_eq!(parsed(&["fun", "keys", "mint", "acme.v1"]).1, "keys mint");
        assert_eq!(
            parsed(&["fun", "--quiet", "migrate", "verify", "--base", "main"]).1,
            "migrate verify"
        );
        assert_eq!(parsed(&["fun", "new", "shop", "--yes"]).1, "new");
    }

    /// The error is logged as it leaves the dispatch, by which time the failing helper's span has
    /// closed. So the event carries the dispatch span's context, and the helper's span is shown
    /// to be the write that failed by the path it names: the one write attempted, of a file inside
    /// the directory the error's cause could not create.
    #[test]
    fn a_failed_command_is_logged_once_under_the_dispatch_span_with_its_cause() {
        let tmp = TempDir::new().expect("tempdir");
        let blocker = tmp.path().join("blocker");
        std::fs::write(&blocker, b"a file, not a directory").expect("writes the blocker");
        let root = blocker.join("shop");
        let path = root.display().to_string();
        let (cli, verb) = parsed(&["fun", "--quiet", "new", "shop", &path, "--yes"]);

        let (result, logs) = logged(|| cli.run(&verb));

        let err = result.expect_err("the project directory cannot be created under a file");
        assert!(
            matches!(&err, CliError::FileIo { path: failed, .. } if *failed == path),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_102");
        let lines: Vec<&str> = logs.lines().collect();
        let error = only_error(&lines, &logs);
        for logged in [
            " command{verb=\"new\"",
            "command=New(NewArgs {",
            "code=\"CLI_102\"",
            &format!("path: \"{path}\""),
            "kind: NotADirectory",
        ] {
            assert!(lines[error].contains(logged), "{logged}: {logs}");
        }
        assert!(!lines[error].contains(":run{"), "{logs}");
        assert!(!lines[error].contains(":write_file{"), "{logs}");

        let writes: Vec<usize> = (0..lines.len())
            .filter(|at| lines[*at].contains(" command{"))
            .filter(|at| lines[*at].ends_with("fun::helpers::write_file: new"))
            .collect();
        assert_eq!(writes.len(), 1, "one write is attempted: {logs}");
        let failing = format!("write_file{{path={}}}", root.join("fun.toml").display());
        assert!(lines[writes[0]].contains(&failing), "{logs}");
        assert!(writes[0] < error, "{logs}");
    }

    #[test]
    fn a_command_with_no_span_of_its_own_still_logs_its_failure_once() {
        let (cli, verb) = parsed(&["fun", "--quiet", "keys", "mint", "../escape"]);

        let (result, logs) = logged(|| cli.run(&verb));

        let err = result.expect_err("a path is no key purpose");
        assert!(
            matches!(&err, CliError::KeyPurposeInvalid { purpose } if purpose == "../escape"),
            "{err:?}"
        );
        assert_eq!(err.error_code(), "CLI_075");
        assert_eq!(err.http_status_code(), 400);
        let errors = error_lines(&logs);
        assert_eq!(errors.len(), 1, "{logs}");
        assert!(errors[0].contains(" command{verb=\"keys mint\""), "{logs}");
        assert!(errors[0].contains("code=\"CLI_075\""), "{logs}");
        assert!(errors[0].contains("purpose: \"../escape\""), "{logs}");
    }

    fn verbs(command: &clap::Command, path: &[String], found: &mut Vec<Vec<String>>) {
        let here: Vec<String> = path
            .iter()
            .cloned()
            .chain(std::iter::once(command.get_name().to_owned()))
            .collect();
        let mut children = command.get_subcommands().peekable();
        if children.peek().is_none() {
            found.push(here);
            return;
        }
        for child in children {
            verbs(child, &here, found);
        }
    }

    /// `debug_assert` misses a verb whose own `--quiet` shadows the global one, so every verb is parsed.
    #[test]
    fn every_verb_parses_without_panicking() {
        Cli::command().debug_assert();
        let mut found = Vec::new();
        verbs(&Cli::command(), &[], &mut found);
        let panicked: Vec<String> = found
            .into_iter()
            .filter(|verb| {
                let argv = verb.clone();
                catch_unwind(move || {
                    let _ = Cli::try_parse_from(argv);
                })
                .is_err()
            })
            .map(|verb| verb.join(" "))
            .collect();
        assert!(
            panicked.is_empty(),
            "these verbs panic when parsed: {panicked:?}"
        );
    }

    fn flags_in(text: &str) -> Vec<String> {
        let bytes = text.as_bytes();
        let mut named = Vec::new();
        let mut at = 0;
        while let Some(offset) = text[at..].find("--") {
            let start = at + offset;
            let inside_a_word =
                start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'-');
            let name: String = text[start + 2..]
                .chars()
                .take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
                .collect();
            if !inside_a_word && name.starts_with(|c: char| c.is_ascii_lowercase()) {
                named.push(name.trim_end_matches('-').to_owned());
            }
            at = start + 2;
        }
        named
    }

    fn accepted(command: &ClapCommand) -> BTreeSet<String> {
        command
            .get_arguments()
            .flat_map(|arg| {
                arg.get_long_and_visible_aliases()
                    .unwrap_or_default()
                    .into_iter()
                    .map(str::to_owned)
            })
            .chain(["help", "version"].map(str::to_owned))
            .collect()
    }

    /// The command a `fun …` command line names, and how many of its words named it.
    fn resolve<'c>(root: &'c ClapCommand, words: &[&str]) -> (&'c ClapCommand, usize) {
        let mut command = root;
        let mut used = 0;
        for word in words {
            match command.find_subcommand(word) {
                Some(sub) => {
                    command = sub;
                    used += 1;
                }
                None => break,
            }
        }
        (command, used)
    }

    /// A flag is this verb's own unless a code span begins `fun …` (that verb's) or another program.
    #[expect(clippy::excessive_nesting, reason = "readability baseline")]
    fn check(root: &ClapCommand, command: &ClapCommand, path: &str, stray: &mut Vec<String>) {
        let help = command.clone().render_long_help().to_string();
        let own = accepted(command);
        for (index, piece) in help.split('`').enumerate() {
            let is_span = index % 2 == 1;
            let line = piece.trim_start().trim_start_matches("-- ").trim_start();
            let words: Vec<&str> = line.split_whitespace().collect();
            let (named_path, accepting) = if !is_span || line.starts_with('-') {
                (path.to_owned(), own.clone())
            } else if words.first() == Some(&"fun") {
                let (target, used) = resolve(root, &words[1..]);
                (words[..=used].join(" "), accepted(target))
            } else {
                continue;
            };
            for flag in flags_in(piece) {
                if !accepting.contains(&flag) {
                    stray.push(format!(
                        "`{path} --help` names --{flag}, which `{named_path}` does not accept"
                    ));
                }
            }
        }
    }

    fn walk(root: &ClapCommand, command: &ClapCommand, path: &str, stray: &mut Vec<String>) {
        check(root, command, path, stray);
        for sub in command.get_subcommands() {
            walk(root, sub, &format!("{path} {}", sub.get_name()), stray);
        }
    }

    #[test]
    fn every_flag_a_help_text_names_is_one_its_command_parses() {
        let mut root = Cli::command();
        root.build();
        let mut stray = Vec::new();
        walk(&root, &root, "fun", &mut stray);
        assert!(stray.is_empty(), "{}", stray.join("\n"));
    }

    #[test]
    fn a_flag_no_parser_accepts_is_caught_in_prose_and_in_a_fun_command_line() {
        let root = ClapCommand::new("fun")
            .subcommand(ClapCommand::new("dev").arg(clap::Arg::new("watch").long("watch")))
            .subcommand(
                ClapCommand::new("build")
                    .about("Builds.")
                    .long_about("Like `fun dev --watch`, `cargo build --features x`; not `fun dev --no-watch`, not --bundle"),
            );
        let mut stray = Vec::new();
        walk(&root, &root, "fun", &mut stray);
        assert_eq!(
            stray,
            [
                "`fun build --help` names --no-watch, which `fun dev` does not accept",
                "`fun build --help` names --bundle, which `fun build` does not accept",
            ]
        );
    }
}
