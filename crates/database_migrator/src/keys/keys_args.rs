//! [`KeysArgs`]: the flags of a migrate binary's `stale` and `reseal`.

use std::str::FromStr;

use fundamental_db::ResealOptions;

use super::ResealEngine;

/// What `stale` and `reseal` were asked to cover, and how a reseal is cut into batches:
/// `--model <name>` (repeatable), `--engine <sql | cql | typeql>`, and for `reseal` alone
/// `--batch-size <n>` and `--max-batches <n>`.
///
/// ```
/// use fundamental_db_migrator::{KeysArgs, ResealEngine};
///
/// let args = KeysArgs::parse(&["--model", "Patient", "--engine", "typeql", "--batch-size", "200"], true)
///     .expect("these are the flags of `reseal`");
/// assert_eq!(args.engine(), Some(ResealEngine::Typeql));
/// assert!(args.names("patient", "Patient") && !args.names("ward", "Ward"));
/// assert_eq!(args.options().batch_size(), 200);
/// // `stale` writes nothing, so it takes no batch flag.
/// assert_eq!(KeysArgs::parse(&["--batch-size", "200"], false), None);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeysArgs {
    batch_size: Option<usize>,
    max_batches: Option<u64>,
    models: Vec<String>,
    engine: Option<ResealEngine>,
}

impl KeysArgs {
    /// The arguments `flags` spell, or `None` for a flag that is unknown, given twice where it
    /// is given once, or without its value. `batched` says whether the batch flags are taken:
    /// they are `reseal`'s. A batch size or a batch count of zero is refused.
    #[must_use]
    pub fn parse<S: AsRef<str>>(flags: &[S], batched: bool) -> Option<Self> {
        let mut args = Self::default();
        let mut rest = flags.iter().map(AsRef::as_ref);
        while let Some(flag) = rest.next() {
            let value = rest.next()?;
            match flag {
                "--model" if !value.is_empty() && !value.starts_with('-') => {
                    args.models.push(value.to_owned());
                }
                "--engine" if args.engine.is_none() => {
                    args.engine = Some(ResealEngine::parse(value)?);
                }
                "--batch-size" if batched && args.batch_size.is_none() => {
                    args.batch_size = Some(positive(value)?);
                }
                "--max-batches" if batched && args.max_batches.is_none() => {
                    args.max_batches = Some(positive(value)?);
                }
                _ => return None,
            }
        }
        Some(args)
    }

    /// The batches a reseal runs in: the defaults of [`ResealOptions`] where no flag said.
    pub fn options(&self) -> ResealOptions {
        let options = ResealOptions::new();
        let options = match self.batch_size {
            Some(size) => options.with_batch_size(size),
            None => options,
        };
        match self.max_batches {
            Some(most) => options.with_max_batches(most),
            None => options,
        }
    }

    /// The engine `--engine` named, when one was.
    #[must_use]
    pub const fn engine(&self) -> Option<ResealEngine> {
        self.engine
    }

    /// Whether `engine` is covered: it is the one `--engine` named, or none was named.
    #[must_use]
    pub fn wants(&self, engine: ResealEngine) -> bool {
        self.engine.is_none_or(|only| only == engine)
    }

    /// The names `--model` gave, in the order given.
    #[must_use]
    pub fn models(&self) -> &[String] {
        &self.models
    }

    /// Whether a model is covered: no `--model` was given, or one names it, by the name it is
    /// stored under (`store`: a table, or a TypeDB label) or by its Rust type (`type_name`),
    /// whatever the case.
    #[must_use]
    pub fn names(&self, store: &str, type_name: &str) -> bool {
        self.models.is_empty() || self.models.iter().any(|name| named(name, store, type_name))
    }
}

/// Whether `name` is `store` or `type_name`, whatever the case.
pub(crate) fn named(name: &str, store: &str, type_name: &str) -> bool {
    name.eq_ignore_ascii_case(store) || name.eq_ignore_ascii_case(type_name)
}

/// A number that is not zero.
fn positive<N: FromStr + Default + PartialEq>(text: &str) -> Option<N> {
    text.parse().ok().filter(|number| *number != N::default())
}

#[cfg(test)]
mod tests {
    use super::{KeysArgs, ResealEngine};

    #[test]
    fn no_flag_covers_every_model_of_every_engine_in_the_default_batches() {
        let args = KeysArgs::parse::<&str>(&[], true).expect("no flag is needed");
        assert!(args.wants(ResealEngine::Sql) && args.wants(ResealEngine::Typeql));
        assert!(args.names("users", "User"));
        assert_eq!(
            (args.options().batch_size(), args.options().max_batches()),
            (500, None)
        );
    }

    #[test]
    fn a_model_is_named_by_its_table_or_its_type_and_may_be_named_several_times() {
        let args = KeysArgs::parse(&["--model", "users", "--model", "Patient"], false)
            .expect("two models");
        assert_eq!(args.models(), ["users", "Patient"]);
        assert!(args.names("users", "User") && args.names("patient", "Patient"));
        assert!(args.names("USERS", "Account") && !args.names("orders", "Order"));
    }

    #[test]
    fn an_engine_leaves_the_other_engines_out() {
        let args = KeysArgs::parse(&["--engine", "cql"], false).expect("one engine");
        assert_eq!(args.engine(), Some(ResealEngine::Cql));
        assert!(args.wants(ResealEngine::Cql) && !args.wants(ResealEngine::Sql));
    }

    #[test]
    fn the_batch_flags_cut_a_reseal_and_are_not_flags_of_stale() {
        let flags = ["--batch-size", "50", "--max-batches", "3"];
        let options = KeysArgs::parse(&flags, true).expect("reseal").options();
        assert_eq!((options.batch_size(), options.max_batches()), (50, Some(3)));
        assert_eq!(KeysArgs::parse(&flags, false), None);
    }

    #[test]
    fn a_flag_that_is_unknown_repeated_valueless_or_zero_is_refused() {
        for refused in [
            &["--dry-run"][..],
            &["--model"],
            &["--model", "--engine"],
            &["--engine", "offline"],
            &["--engine", "sql", "--engine", "cql"],
            &["--batch-size", "0"],
            &["--batch-size", "many"],
            &["--batch-size", "5", "--batch-size", "6"],
            &["--max-batches", "0"],
            &["--max-batches", "-1"],
            &["users"],
        ] {
            assert_eq!(KeysArgs::parse(refused, true), None, "{refused:?}");
        }
    }
}
