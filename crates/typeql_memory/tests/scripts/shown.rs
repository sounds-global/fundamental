//! An outcome as text two backends can be compared by.

use std::fmt::Debug;

use fundamental_core::Error as _;
use fundamental_typeql::{Answer, TypeqlError, TypeqlResult};

/// An outcome: the value's `Debug`, or the refusal as [`refusal`] shows it.
pub fn shown<T: Debug>(outcome: &TypeqlResult<T>) -> String {
    match outcome {
        Ok(value) => masked(&format!("ok {value:?}")),
        Err(error) => refusal(error),
    }
}

/// The two codes an instance that owns too few of several attributes is refused with at
/// commit: `DVL8` when the engine comes to its key first, `DVL10` when it comes to another
/// attribute first. The engine keeps the constraints it checks in a hash set, so which it
/// names is not the same from one process to the next, on a server as in memory. The root
/// code under both is `CNT5`.
const FIRST_OF_SEVERAL: [&str; 2] = ["DVL8", "DVL10"];

/// A refusal: the framework's code, the server's code, and every code the server's account
/// names, in its order. The account's words quote instance ids and are not compared.
pub fn refusal(error: &TypeqlError) -> String {
    let codes: Vec<&str> = error
        .server_detail()
        .map(bracketed)
        .unwrap_or_default()
        .into_iter()
        .map(|code| {
            if FIRST_OF_SEVERAL.contains(&code) {
                "DVL8|DVL10"
            } else {
                code
            }
        })
        .collect();
    format!(
        "refused {} [{}] {}: {}",
        error.error_code(),
        error.server_code().unwrap_or("-"),
        error.developer_message().unwrap_or_default(),
        codes.join(" < ")
    )
}

/// An answer: its rows or documents, in the backend's order when `ordered` and sorted
/// otherwise.
pub fn answered(outcome: TypeqlResult<Answer>, ordered: bool) -> String {
    let mut lines: Vec<String> = match outcome {
        Err(error) => return refusal(&error),
        Ok(Answer::Rows(rows)) => rows
            .iter()
            .map(|row| masked(&format!("{:?}", row.columns())))
            .collect(),
        Ok(Answer::Documents(documents)) => documents.iter().map(ToString::to_string).collect(),
        Ok(other) => return format!("ok {other:?}"),
    };
    if !ordered {
        lines.sort();
    }
    format!("ok {} answers\n{}", lines.len(), lines.join("\n"))
}

/// `text` with every instance token (`0x…`) replaced by one mark: a backend's tokens are its
/// own.
fn masked(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("0x") {
        out.push_str(&rest[..at]);
        out.push_str("0x#");
        rest = rest[at + 2..].trim_start_matches(|c: char| c.is_ascii_hexdigit());
    }
    out.push_str(rest);
    out
}

/// The codes `detail` names in square brackets, such as `CNT9`, in its order.
fn bracketed(detail: &str) -> Vec<&str> {
    detail
        .split('[')
        .skip(1)
        .filter_map(|after| after.split_once(']').map(|(code, _)| code))
        .filter(|code| {
            code.len() >= 4
                && code.chars().take(3).all(|c| c.is_ascii_uppercase())
                && code.chars().skip(3).all(|c| c.is_ascii_digit())
        })
        .collect()
}
