//! [`ReductionKind`]: the reductions TypeQL computes over one variable.

/// What a `reduce` stage computes of an attribute's values.
///
/// A count reduces no attribute, so it is not among them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReductionKind {
    /// The sum: zero of no values.
    Sum,
    /// The least value.
    Min,
    /// The greatest value.
    Max,
    /// The arithmetic mean.
    Mean,
    /// The median.
    Median,
    /// The sample standard deviation.
    Std,
}

impl ReductionKind {
    /// The reducer's name as TypeQL writes it.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Min => "min",
            Self::Max => "max",
            Self::Mean => "mean",
            Self::Median => "median",
            Self::Std => "std",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reduction_is_named_as_typeql_names_it() {
        let named = [
            ReductionKind::Sum,
            ReductionKind::Min,
            ReductionKind::Max,
            ReductionKind::Mean,
            ReductionKind::Median,
            ReductionKind::Std,
        ]
        .map(ReductionKind::keyword);
        assert_eq!(named, ["sum", "min", "max", "mean", "median", "std"]);
    }
}
