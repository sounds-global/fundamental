//! [`DocumentAccess`]: what a person may do with one document.

/// The answer of [`DocumentGate::open`](crate::hub::DocumentGate::open).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentAccess {
    /// The person receives the document and every update, and sends none.
    Read,
    /// The person also sends updates, each asked of the gate.
    Write,
    /// The person is not let in, and learns nothing about the document.
    No,
}

impl DocumentAccess {
    /// Whether the person receives the document.
    #[must_use]
    pub fn reads(self) -> bool {
        self != Self::No
    }

    /// Whether the person may send updates.
    #[must_use]
    pub fn writes(self) -> bool {
        self == Self::Write
    }
}

#[cfg(test)]
mod tests {
    use super::DocumentAccess;

    #[test]
    fn a_writer_reads_and_a_reader_does_not_write() {
        let may = [
            DocumentAccess::Write,
            DocumentAccess::Read,
            DocumentAccess::No,
        ]
        .map(|access| (access.reads(), access.writes()));

        assert_eq!(may, [(true, true), (true, false), (false, false)]);
    }
}
