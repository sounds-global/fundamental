//! [`ResealEngine`]: a store whose models can hold encrypted fields.

use std::fmt::{Display, Formatter, Result as FmtResult};

/// A backend of a migrate binary whose models `stale` and `reseal` reach, as `--engine` names
/// it. An on-device store is not one: its rows are sealed on the device, with keys this binary
/// never holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ResealEngine {
    /// YSQL: the models of `sql = (<conn>, [...])`.
    Sql,
    /// YCQL: the models of `cql = (<conn>, [...])`.
    Cql,
    /// TypeDB: the entities and relations of the `typeql` schema.
    Typeql,
}

impl ResealEngine {
    /// The engine `word` names: `sql`, `cql` or `typeql`.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "sql" => Some(Self::Sql),
            "cql" => Some(Self::Cql),
            "typeql" => Some(Self::Typeql),
            _ => None,
        }
    }

    /// The word that names it, on the command line and in a report.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Sql => "sql",
            Self::Cql => "cql",
            Self::Typeql => "typeql",
        }
    }

    /// What one stored thing of it is called: what `stale` counts.
    #[cfg(feature = "keys")]
    pub(crate) const fn unit(self) -> &'static str {
        match self {
            Self::Sql | Self::Cql => "row(s)",
            Self::Typeql => "instance(s)",
        }
    }
}

impl Display for ResealEngine {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        f.write_str(self.word())
    }
}

#[cfg(test)]
mod tests {
    use super::ResealEngine;

    #[test]
    fn each_engine_is_named_by_its_word_and_by_no_other() {
        for engine in [ResealEngine::Sql, ResealEngine::Cql, ResealEngine::Typeql] {
            assert_eq!(ResealEngine::parse(engine.word()), Some(engine));
            assert_eq!(engine.to_string(), engine.word());
        }
        for other in ["", "SQL", "offline", "typedb", "sql "] {
            assert_eq!(ResealEngine::parse(other), None, "{other:?}");
        }
    }
}
