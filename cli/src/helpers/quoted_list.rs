//! [`quoted_list`]: items in double quotes, joined as a TOML array's body or an error lists them.

use std::fmt::Display;

/// `items`, each in double quotes, joined by commas: `"sync", "fundamental/sync_server"`;
/// empty for no items.
pub(crate) fn quoted_list<I>(items: I) -> String
where
    I: IntoIterator,
    I::Item: Display,
{
    items
        .into_iter()
        .map(|item| format!("\"{item}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_item_is_quoted_and_joined_by_commas() {
        assert_eq!(
            quoted_list(["sync", "fundamental/sync_server"]),
            "\"sync\", \"fundamental/sync_server\""
        );
    }

    #[test]
    fn one_item_has_no_separator() {
        assert_eq!(quoted_list(["server"]), "\"server\"");
    }

    #[test]
    fn no_items_is_empty() {
        assert_eq!(quoted_list(Vec::<&str>::new()), "");
    }
}
