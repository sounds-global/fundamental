//! An engine refusal as the error the driver's backend makes of a server's.

use fundamental_typeql::TypeqlError;
use typedb_error::TypeDBError;

/// What the server's transaction service puts around an engine error before it sends it: its
/// own code and sentence, outermost last. A driver prints every line, so every line is in the
/// error's `detail`.
pub(crate) const QUERY_FAILED: &[&str] = &["[TSV11] Query failed."];
pub(crate) const SCHEMA_QUERY_FAILED: &[&str] =
    &["[TSV10] Aborting transaction due to failed schema query."];
pub(crate) const DATA_COMMIT_FAILED: &[&str] = &[
    "[SRV19] Data commit failed.",
    "[TSV5] Data transaction commit failed.",
];
pub(crate) const SCHEMA_COMMIT_FAILED: &[&str] = &[
    "[SRV18] Schema commit failed.",
    "[TSV6] Schema transaction commit failed.",
];
pub(crate) const OPEN_FAILED: &[&str] = &["[SRV22] Failed to open transaction."];

/// What the driver says of an operation on a transaction the server has ended.
const CLOSED: &str =
    "[CXN07] Connection Error: The transaction is closed and no further operation is allowed.";

/// One refusal as a server sends it: the code of the root cause, and every error of the chain
/// as the engine words it, root cause first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Report {
    code: String,
    trace: Vec<String>,
}

impl Report {
    /// The refusal of an engine error, under the lines the server wraps it in.
    pub(crate) fn of<E: TypeDBError + Sync>(error: &E, wrappers: &[&str]) -> Self {
        let mut trace = error.stack_trace();
        trace.extend(wrappers.iter().map(|line| (*line).to_owned()));
        Self {
            code: error.root_source_typedb_error().code().to_owned(),
            trace,
        }
    }

    /// A refusal of the transaction service itself, which has no cause under it.
    pub(crate) fn service(code: &str, sentence: &str) -> Self {
        Self {
            code: code.to_owned(),
            trace: vec![format!("[{code}] {sentence}")],
        }
    }

    /// The code of the root cause.
    pub(crate) fn code(&self) -> &str {
        &self.code
    }

    /// The error [`DriverBackend`](fundamental_typeql::DriverBackend) makes of this refusal:
    /// the driver's text of it as the detail, classified by the root code and then by every
    /// bracketed code of that text, in the text's order.
    pub(crate) fn error(&self) -> TypeqlError {
        let detail = format!("\n{}", self.trace.join("\nCaused: "));
        let codes: Vec<String> = std::iter::once(self.code.as_str())
            .filter(|code| !code.is_empty())
            .chain(bracketed_codes(&detail))
            .map(str::to_owned)
            .collect();
        TypeqlError::from_server_codes(codes.iter().map(String::as_str), detail)
    }
}

/// The error of an operation on a transaction that has ended: the refusal that ended it, as
/// the driver keeps answering it, or the driver's own word that the transaction is closed.
pub(crate) fn closed(by: Option<&Report>) -> TypeqlError {
    by.map_or_else(
        || TypeqlError::Connection {
            detail: CLOSED.to_owned(),
        },
        Report::error,
    )
}

/// Every bracketed error code of `text`, in order: the driver backend's own reading.
fn bracketed_codes(text: &str) -> impl Iterator<Item = &str> {
    text.split('[')
        .skip(1)
        .filter_map(|rest| rest.split_once(']').map(|(inside, _)| inside))
        .filter(|inside| is_error_code(inside))
}

/// Whether `candidate` has the shape of a code: two to four capitals, then digits.
fn is_error_code(candidate: &str) -> bool {
    let letters = candidate.bytes().take_while(u8::is_ascii_uppercase).count();
    let digits = &candidate[letters..];
    (2..=4).contains(&letters) && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_refusal_is_a_server_error_under_its_own_code() {
        let refused = Report::service("TSV9", "No writes here.").error();

        assert!(
            matches!(&refused, TypeqlError::Server { code, detail }
                if code == "TSV9" && detail == "\n[TSV9] No writes here."),
            "{refused:?}"
        );
    }

    #[test]
    fn an_inner_code_with_a_variant_decides() {
        let report = Report {
            code: "CNT9".to_owned(),
            trace: vec![
                "[CNT9] Taken for [person].".to_owned(),
                "[QEX14] Write failed.".to_owned(),
            ],
        };

        let refused = report.error();

        assert!(
            matches!(&refused, TypeqlError::UniqueViolation { code, detail }
                if code == "CNT9"
                    && detail == "\n[CNT9] Taken for [person].\nCaused: [QEX14] Write failed."),
            "{refused:?}"
        );
    }

    #[test]
    fn a_transaction_ended_without_a_refusal_is_a_connection_error() {
        let refused = closed(None);

        assert!(
            matches!(&refused, TypeqlError::Connection { detail } if detail.starts_with("[CXN07]")),
            "{refused:?}"
        );
    }

    #[test]
    fn a_transaction_ended_by_a_refusal_keeps_answering_it() {
        let conflict = Report::service("STC2", "Isolation conflict.");

        assert!(closed(Some(&conflict)).is_conflict());
    }

    #[test]
    fn brackets_around_anything_else_are_no_code() {
        for text in ["[person]", "[]", "[A1]", "[ABCDE1]", "[CNT]", "[cnt9]"] {
            assert_eq!(bracketed_codes(text).count(), 0, "{text}");
        }
    }
}
