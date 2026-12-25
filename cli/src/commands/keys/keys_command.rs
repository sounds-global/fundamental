//! [`KeysCommand`]: the subcommands of `fun keys`.

use clap::Subcommand;

use super::{KeysResealArgs, KeysRunArgs};

#[derive(Debug, Subcommand)]
pub(crate) enum KeysCommand {
    /// Write a new key version as `secrets/<purpose>/<version>.key` and print the lines that read it
    Mint {
        /// The keyring's purpose, as the code that reads it names it (`acme.session-token.v1`)
        #[arg(required_unless_present = "missing")]
        purpose: Option<String>,
        /// The version to write; the first is 1
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u16).range(1..))]
        key_version: u16,
        /// Write every key file the project's settings read under `secrets/` that is not there
        /// yet, and print each; a file that is there is kept
        #[arg(long, conflicts_with_all = ["purpose", "key_version"])]
        missing: bool,
    },

    /// Count, per model, the stored rows that hold an encrypted value not under its current key
    ///
    /// Runs the app's migrate binary (`migrate stale`), which reads every SQL, CQL and TypeDB
    /// model that has an encrypted field, with the app's own key manager. Nothing is decrypted
    /// or written.
    ///
    /// Exits 0 only when no model holds a stale value, and non-zero while one does (`CLI_130`),
    /// so a pipeline can gate retiring a key version on it: retire the version once this passes.
    Stale(KeysRunArgs),

    /// Seal every stale encrypted value again under its field's current key
    ///
    /// Runs the app's migrate binary (`migrate reseal`) over every SQL, CQL and TypeDB model
    /// that has an encrypted field, in batches, beside the running application. It can be
    /// stopped and run again; a run that finds nothing stale writes nothing.
    ///
    /// Exits 0 only when every model's run was clean, and non-zero (`CLI_131`) when a value
    /// was left under an older key: its key is not held, it does not open, or `--max-batches`
    /// stopped the run first. Each model's line says which.
    Reseal(KeysResealArgs),
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::KeysCommand;

    #[derive(Debug, Parser)]
    struct Keys {
        #[command(subcommand)]
        command: KeysCommand,
    }

    fn parsed(words: &[&str]) -> Result<KeysCommand, clap::Error> {
        Keys::try_parse_from(words).map(|keys| keys.command)
    }

    #[test]
    fn missing_stands_in_for_the_purpose() {
        let Ok(KeysCommand::Mint {
            purpose, missing, ..
        }) = parsed(&["keys", "mint", "--missing"])
        else {
            panic!("a mint");
        };
        assert_eq!(purpose, None);
        assert!(missing);
    }

    #[test]
    fn stale_passes_its_models_and_engine_on_to_the_binary() {
        let flags = [
            "keys", "stale", "--app", "main", "--model", "Patient", "--model", "users", "--engine",
            "typeql",
        ];
        let Ok(KeysCommand::Stale(args)) = parsed(&flags) else {
            panic!("a stale");
        };
        assert_eq!(
            (args.app.as_deref(), args.bin.as_deref()),
            (Some("main"), None)
        );
        let expected = [
            "stale", "--model", "Patient", "--model", "users", "--engine", "typeql",
        ];
        assert_eq!(args.words("stale"), expected);

        let Ok(KeysCommand::Stale(bare)) = parsed(&["keys", "stale"]) else {
            panic!("a stale");
        };
        assert_eq!(bare.words("stale"), ["stale"]);
    }

    #[test]
    fn reseal_passes_its_batches_on_and_a_dry_run_is_a_stale() {
        let flags = [
            "keys",
            "reseal",
            "--batch-size",
            "200",
            "--max-batches",
            "5",
        ];
        let Ok(KeysCommand::Reseal(args)) = parsed(&flags) else {
            panic!("a reseal");
        };
        let expected = ["reseal", "--batch-size", "200", "--max-batches", "5"];
        assert_eq!(args.words(), expected);

        let flags = ["keys", "reseal", "--dry-run", "--engine", "sql"];
        let Ok(KeysCommand::Reseal(dry)) = parsed(&flags) else {
            panic!("a reseal");
        };
        assert_eq!(
            (dry.command(), dry.words()),
            (
                "stale",
                vec!["stale".to_owned(), "--engine".to_owned(), "sql".to_owned()]
            )
        );
    }

    #[test]
    fn flags_the_binary_would_refuse_are_refused_before_it_is_built() {
        for words in [
            &["keys", "stale", "--batch-size", "2"][..],
            &["keys", "stale", "--engine", "offline"],
            &["keys", "reseal", "--batch-size", "0"],
            &["keys", "reseal", "--max-batches", "0"],
            &["keys", "reseal", "--dry-run", "--batch-size", "2"],
            &["keys", "reseal", "Patient"],
        ] {
            assert!(parsed(words).is_err(), "{words:?}");
        }
    }

    #[test]
    fn the_help_of_stale_and_reseal_says_what_their_exit_status_means() {
        use clap::CommandFactory;

        let mut keys = Keys::command();
        for (name, code) in [("stale", "CLI_130"), ("reseal", "CLI_131")] {
            let command = keys.find_subcommand_mut(name).expect("a subcommand");
            let help = command.render_long_help().to_string();
            assert!(help.contains("Exits 0 only when"), "{help}");
            assert!(help.contains(code), "{help}");
        }
    }

    #[test]
    fn a_mint_names_a_purpose_or_missing_and_never_both() {
        for words in [
            &["keys", "mint"][..],
            &["keys", "mint", "acme.v1", "--missing"],
            &["keys", "mint", "--missing", "--key-version", "2"],
        ] {
            assert!(parsed(words).is_err(), "{words:?}");
        }
    }
}
