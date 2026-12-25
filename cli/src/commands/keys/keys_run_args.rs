//! [`KeysRunArgs`]: the arguments `fun keys stale` and `fun keys reseal` share, which run an
//! app's `migrate` binary.

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct KeysRunArgs {
    /// The app whose `migrate` binary to run (default: the one app that has one)
    #[arg(long)]
    pub(crate) app: Option<String>,
    /// The migration binary (a `[[bin]]` using `migrate_main!`; default `<app>-migrate`, then `migrate`)
    #[arg(long)]
    pub(crate) bin: Option<String>,
    /// Only this model, named by its table or TypeDB label or by its Rust type; repeatable
    #[arg(long = "model", value_name = "NAME")]
    pub(crate) models: Vec<String>,
    /// Only the models of this engine
    #[arg(long, value_parser = ["sql", "cql", "typeql"])]
    pub(crate) engine: Option<String>,
}

impl KeysRunArgs {
    /// The words the binary's `command` is run with: the command, then the flags given.
    pub(crate) fn words(&self, command: &str) -> Vec<String> {
        let mut words = vec![command.to_owned()];
        for model in &self.models {
            words.extend(["--model".to_owned(), model.clone()]);
        }
        if let Some(engine) = &self.engine {
            words.extend(["--engine".to_owned(), engine.clone()]);
        }
        words
    }
}
