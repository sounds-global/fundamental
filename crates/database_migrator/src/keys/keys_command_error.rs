//! [`KeysCommandError`]: what a migrate binary's `stale` and `reseal` answer when they cannot
//! run, and when what they found is not clean.

use fundamental_macros::Error;

/// A `stale` or a `reseal` that could not run, or that ran and found a key that cannot be
/// retired yet.
///
/// The two findings, [`Stale`](Self::Stale) and [`NotClean`](Self::NotClean), are not failures
/// of the command: [`run_main`](crate::run_main) exits `3` for them and `1` for every other
/// error, so a pipeline can tell "values still need an old key" from "the command broke".
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum KeysCommandError {
    /// The binary has no backend whose models hold encrypted fields.
    #[error(
        code = "MIGRATE_KEYS_001",
        message = "`{command}` covers the encrypted fields of SQL, CQL and TypeDB models, and \
                   this binary has none of those backends",
        status = 400
    )]
    NoEngine {
        /// The subcommand that was run.
        command: String,
    },

    /// No key manager could be built for the app.
    #[error(
        code = "MIGRATE_KEYS_002",
        message = "no key manager could be built from this app's `[encryption]` settings: \
                   {reason}. Configure the keys the models name, or give `migrate_main!` \
                   `keys = <expr>`, the `SharedKeyManager` the app itself seals with",
        status = 500
    )]
    NoKeyManager {
        /// What the settings lack; never key material.
        reason: String,
    },

    /// `--model` named something that is no model with an encrypted field.
    #[error(
        code = "MIGRATE_KEYS_003",
        message = "no model with an encrypted field is named {names}; this binary has: {known}",
        status = 404
    )]
    UnknownModel {
        /// The names given that matched nothing, comma-separated.
        names: String,
        /// The models there are, comma-separated.
        known: String,
    },

    /// `--engine` named a backend the binary was not given.
    #[error(
        code = "MIGRATE_KEYS_004",
        message = "`--engine {engine}` names a backend this binary does not have",
        status = 400
    )]
    EngineAbsent {
        /// The engine named.
        engine: String,
    },

    /// `stale` found values that are not under their field's current key.
    #[error(
        code = "MIGRATE_KEYS_005",
        message = "{models} model(s) hold values that are not under their field's current key, \
                   or cannot be read by this binary; no older key can be retired. Run `reseal`",
        status = 409
    )]
    Stale {
        /// How many models are not clean.
        models: usize,
    },

    /// `reseal` ran, and at least one model's run was not clean.
    #[error(
        code = "MIGRATE_KEYS_006",
        message = "the reseal of {models} model(s) was not clean: values were left under an \
                   older key, or `--max-batches` stopped the run first; the lines above say \
                   which. Run it again once every key they name is held",
        status = 409
    )]
    NotClean {
        /// How many models are not clean.
        models: usize,
    },
}

impl KeysCommandError {
    /// The code of [`Stale`](Self::Stale).
    pub(crate) const STALE: &'static str = "MIGRATE_KEYS_005";

    /// The code of [`NotClean`](Self::NotClean).
    pub(crate) const NOT_CLEAN: &'static str = "MIGRATE_KEYS_006";
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;

    use super::KeysCommandError;

    #[test]
    fn the_two_findings_carry_the_codes_the_exit_status_is_read_from() {
        let stale = KeysCommandError::Stale { models: 2 };
        let unclean = KeysCommandError::NotClean { models: 1 };
        assert_eq!(stale.error_code(), KeysCommandError::STALE);
        assert_eq!(unclean.error_code(), KeysCommandError::NOT_CLEAN);
        assert!(stale.to_string().starts_with("2 model(s) hold values"));
        assert!(unclean.to_string().contains("--max-batches"), "{unclean}");
    }

    #[test]
    fn a_missing_key_manager_says_what_the_settings_lack_and_the_way_out() {
        let refused = KeysCommandError::NoKeyManager {
            reason: "key 'pii' has no purpose".to_owned(),
        };
        assert_eq!(refused.error_code(), "MIGRATE_KEYS_002");
        let said = refused.to_string();
        assert!(said.contains("key 'pii' has no purpose"), "{said}");
        assert!(said.contains("keys = <expr>"), "{said}");
    }

    #[test]
    fn an_unknown_model_lists_the_models_there_are() {
        let refused = KeysCommandError::UnknownModel {
            names: "Pacient".to_owned(),
            known: "sql users (User), typeql patient (Patient)".to_owned(),
        };
        assert_eq!(refused.error_code(), "MIGRATE_KEYS_003");
        assert!(refused.to_string().ends_with("typeql patient (Patient)"));
    }
}
