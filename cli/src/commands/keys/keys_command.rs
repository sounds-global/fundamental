//! [`KeysCommand`]: the subcommands of `fun keys`.

use clap::Subcommand;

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
        let KeysCommand::Mint {
            purpose, missing, ..
        } = parsed(&["keys", "mint", "--missing"]).expect("parses");
        assert_eq!(purpose, None);
        assert!(missing);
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
