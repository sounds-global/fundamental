//! `fun keys mint`: a new key file and the configuration lines that read it, or with `--missing`
//! every key file the settings read and the project does not hold. `fun keys stale` and
//! `fun keys reseal` run the app's migrate binary.

use std::path::Path;

use fundamental_manifest::Manifest;

use super::{KeysArgs, KeysCommand};
use crate::commands::keys::mint::mint_key_file;
use crate::commands::keys::missing::mint_missing;
use crate::commands::keys::run_binary::run_binary;
use crate::emit::emit;
use crate::helpers::Project;
use crate::{CliResult, CommandContext};

/// Beside the manifest and out of the repository.
const SECRETS: &str = "secrets";

/// Writes the key version under `secrets/` and prints the keyring configuration that reads it.
/// With `--missing`, writes each key file the project's settings read under `secrets/` that is
/// not there, and prints each file written.
///
/// # Errors
/// [`CliError::KeyPurposeInvalid`](crate::CliError::KeyPurposeInvalid),
/// [`CliError::KeyExists`](crate::CliError::KeyExists) or
/// [`CliError::KeyUnwritable`](crate::CliError::KeyUnwritable); with `--missing` also
/// [`CliError::NotInProject`](crate::CliError::NotInProject) and
/// [`CliError::Manifest`](crate::CliError::Manifest). `stale` and `reseal` give what
/// `run_binary` does: [`CliError::KeysStale`](crate::CliError::KeysStale),
/// [`CliError::ResealNotClean`](crate::CliError::ResealNotClean),
/// [`CliError::KeysCommandFailed`](crate::CliError::KeysCommandFailed), or what choosing and
/// starting the app's migrate binary gives.
pub(crate) fn run(args: &KeysArgs, ctx: &CommandContext) -> CliResult<()> {
    match &args.command {
        KeysCommand::Mint {
            purpose: Some(purpose),
            key_version: version,
            ..
        } => {
            let path = mint_key_file(Path::new(SECRETS), purpose, *version)?;
            let file = path.to_string_lossy().replace('\\', "/");
            println!(
                "current = {version}\nversions = [{{ version = {version}, material = \"${{file:{file}}}\" }}]"
            );
            Ok(())
        }
        // No purpose: the arguments allow that only with `--missing`.
        KeysCommand::Mint { purpose: None, .. } => {
            let project = Project::discover()?;
            let manifest = Manifest::load(project.root())?;
            let written = mint_missing(&project.root().join(SECRETS), manifest.as_table())?;
            if written.is_empty() {
                ctx.ui()
                    .status("every key file the settings read is there; nothing written");
            }
            for path in written {
                let shown = path.strip_prefix(project.root()).unwrap_or(&path);
                emit(&shown.to_string_lossy().replace('\\', "/"));
            }
            Ok(())
        }
        KeysCommand::Stale(args) => run_binary("stale", args, &args.words("stale"), ctx),
        KeysCommand::Reseal(args) => run_binary(args.command(), &args.run, &args.words(), ctx),
    }
}
