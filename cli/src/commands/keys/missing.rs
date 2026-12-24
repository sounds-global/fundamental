//! The key files a project's settings read and nobody has written yet.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::mint::mint_key_file;
use crate::CliError;

/// What opens a reference to a key file under `secrets/`, as `fun keys mint` prints one.
const OPENING: &str = "${file:secrets/";

/// A key file the settings read: `secrets/<purpose>/<version>.key`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct KeyReference {
    purpose: String,
    version: u16,
}

impl KeyReference {
    /// The file under `secrets`, whether or not it is there.
    fn file(&self, secrets: &Path) -> PathBuf {
        secrets
            .join(&self.purpose)
            .join(format!("{}.key", self.version))
    }
}

/// Every key file `settings` read, each once, by purpose and then version. A `${file:…}` that
/// names anything but `secrets/<purpose>/<version>.key` is no key of `fun keys mint`'s, and is
/// left out.
pub(super) fn key_references(settings: &toml::Table) -> BTreeSet<KeyReference> {
    let mut found = BTreeSet::new();
    for value in settings.values() {
        collect(value, &mut found);
    }
    found
}

fn collect(value: &toml::Value, found: &mut BTreeSet<KeyReference>) {
    match value {
        toml::Value::String(text) => found.extend(references_in(text)),
        toml::Value::Array(items) => items.iter().for_each(|item| collect(item, found)),
        toml::Value::Table(table) => table.values().for_each(|item| collect(item, found)),
        _ => {}
    }
}

/// The key files `text` names, a default after `:-` or none.
fn references_in(text: &str) -> impl Iterator<Item = KeyReference> + '_ {
    text.match_indices(OPENING).filter_map(|(at, opening)| {
        let rest = &text[at + opening.len()..];
        let path = &rest[..rest.find(['}', ':'])?];
        let (purpose, file) = path.split_once('/')?;
        let written = file.strip_suffix(".key")?;
        let version: u16 = written.parse().ok()?;
        // `01.key` is not the file version 1 is written to.
        (version > 0 && version.to_string() == written).then(|| KeyReference {
            purpose: purpose.to_owned(),
            version,
        })
    })
}

/// Writes each key file `settings` read that `secrets` does not hold, and returns those written.
/// A file that is there is left as it is.
///
/// # Errors
///
/// As [`mint_key_file`], for the first file that cannot be written; those before it stay.
pub(super) fn mint_missing(
    secrets: &Path,
    settings: &toml::Table,
) -> Result<Vec<PathBuf>, CliError> {
    key_references(settings)
        .into_iter()
        .filter(|reference| !reference.file(secrets).exists())
        .map(|reference| mint_key_file(secrets, &reference.purpose, reference.version))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{key_references, mint_missing};

    const SETTINGS: &str = r#"
        # A comment names "${file:secrets/commented.v1/1.key}" and is no setting.
        [encryption]
        config_keys = [
            { id = "seal", material = "${file:secrets/example.seal.v1/1.key:-}" },
            { id = "handle", material = "${file:secrets/example.handle.v1/2.key}" },
        ]

        [apps.account.sign_in]
        reply_key = "${file:secrets/example.reply.v1/1.key:-}"
        again = "${file:secrets/example.reply.v1/1.key}"
        pem = "${file:secrets/genesis_key.pem:-}"
        elsewhere = "${file:/run/secrets/example.pii.v1/1.key}"
        padded = "${file:secrets/example.padded.v1/01.key}"
        nested = "${file:secrets/a/b/1.key}"
        plain = "${HOME:-nowhere}"
    "#;

    fn settings() -> toml::Table {
        SETTINGS.parse().expect("valid settings")
    }

    fn named(references: impl IntoIterator<Item = super::KeyReference>) -> Vec<String> {
        references
            .into_iter()
            .map(|reference| format!("{}/{}", reference.purpose, reference.version))
            .collect()
    }

    #[test]
    fn the_keys_are_those_the_settings_read_under_secrets_each_once() {
        assert_eq!(
            named(key_references(&settings())),
            [
                "example.handle.v1/2",
                "example.reply.v1/1",
                "example.seal.v1/1"
            ]
        );
    }

    #[test]
    fn each_missing_key_is_written_and_one_that_is_there_is_kept() {
        let dir = tempfile::tempdir().expect("a directory");
        let held = dir.path().join("example.seal.v1").join("1.key");
        std::fs::create_dir_all(held.parent().expect("a parent")).expect("made");
        std::fs::write(&held, "kept\n").expect("written");

        let written = mint_missing(dir.path(), &settings()).expect("minted");

        assert_eq!(
            written,
            [
                dir.path().join("example.handle.v1").join("2.key"),
                dir.path().join("example.reply.v1").join("1.key"),
            ]
        );
        let handle = std::fs::read_to_string(&written[0]).expect("readable");
        assert!(handle.starts_with("example.handle.v1:2:"), "{handle}");
        assert_eq!(std::fs::read_to_string(&held).expect("readable"), "kept\n");
    }

    #[test]
    fn a_second_run_writes_nothing() {
        let dir = tempfile::tempdir().expect("a directory");
        mint_missing(dir.path(), &settings()).expect("minted");
        let again = mint_missing(dir.path(), &settings()).expect("nothing to do");
        assert!(again.is_empty(), "{again:?}");
    }
}
