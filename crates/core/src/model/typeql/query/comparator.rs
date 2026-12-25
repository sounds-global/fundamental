//! [`Comparator`]: the comparison operators of TypeQL that take a bound value.

/// A TypeQL comparison operator whose right side is a bound value.
///
/// `like` is not among them: TypeDB takes its regex as a literal only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Comparator {
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `>`
    Gt,
    /// `>=`
    Gte,
    /// `<`
    Lt,
    /// `<=`
    Lte,
    /// `contains`: the string holds the value, whatever the case of either.
    Contains,
}

impl Comparator {
    /// The operator as TypeQL writes it.
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Eq => "==",
            Self::Ne => "!=",
            Self::Gt => ">",
            Self::Gte => ">=",
            Self::Lt => "<",
            Self::Lte => "<=",
            Self::Contains => "contains",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_comparator_is_written_as_typeql_writes_it() {
        let written = [
            Comparator::Eq,
            Comparator::Ne,
            Comparator::Gt,
            Comparator::Gte,
            Comparator::Lt,
            Comparator::Lte,
            Comparator::Contains,
        ]
        .map(Comparator::symbol);
        assert_eq!(written, ["==", "!=", ">", ">=", "<", "<=", "contains"]);
    }
}
