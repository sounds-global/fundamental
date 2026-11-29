//! [`sanitize_crate_name`]: a package name as the identifier Rust code calls it by.

/// Hyphens, legal in a package name but not a Rust path, become underscores.
pub(crate) fn sanitize_crate_name(name: &str) -> String {
    name.replace('-', "_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyphens_become_underscores() {
        assert_eq!(sanitize_crate_name("my-app-two"), "my_app_two");
    }

    #[test]
    fn a_name_without_hyphens_is_kept() {
        assert_eq!(sanitize_crate_name("my_app"), "my_app");
    }
}
