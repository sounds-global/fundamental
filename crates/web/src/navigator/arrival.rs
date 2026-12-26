/// How a navigation reaches its page, which decides what it does to the browser's history.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Arrival {
    /// A link to another address was followed: the page becomes a new history entry.
    Push,
    /// A link to the address on screen was followed: the page takes its entry's place.
    Replace,
    /// The reader went back or forward: the browser already moved to the entry, which this
    /// names when the navigator made it.
    Traverse {
        /// The entry arrived at, or `None` for one the navigator did not make.
        entry: Option<f64>,
    },
}

impl Arrival {
    /// Whether the browser's address already is the page's when the navigation starts, so
    /// that giving up means loading it again rather than going to it.
    pub(crate) fn is_there_already(self) -> bool {
        matches!(self, Self::Traverse { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::Arrival;

    #[test]
    fn only_a_traversal_starts_at_its_address() {
        assert!(Arrival::Traverse { entry: None }.is_there_already());
        assert!(Arrival::Traverse { entry: Some(7.0) }.is_there_already());
        assert!(!Arrival::Push.is_there_already());
        assert!(!Arrival::Replace.is_there_already());
    }
}
