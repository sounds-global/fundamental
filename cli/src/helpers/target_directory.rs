//! [`target_directory`]: where an answer of `cargo metadata` says the build goes.

use std::path::PathBuf;

use serde_json::Value;

/// The `target_directory` an answer of `cargo metadata` names.
pub(crate) fn target_directory(metadata: &Value) -> Option<PathBuf> {
    metadata
        .get("target_directory")
        .and_then(Value::as_str)
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::*;

    #[test]
    fn a_named_directory_is_returned() {
        let metadata = json!({"target_directory": "/work/target"});
        assert_eq!(
            target_directory(&metadata).as_deref(),
            Some(Path::new("/work/target"))
        );
    }

    #[test]
    fn an_answer_without_a_target_directory_names_none() {
        assert_eq!(target_directory(&json!({})), None);
    }

    #[test]
    fn a_target_directory_that_is_not_text_names_none() {
        assert_eq!(target_directory(&json!({"target_directory": 3})), None);
    }
}
