//! [`bare_name`]: the last segment of a path, as an import binds it.

/// The last segment of the path `path`: `CreateInvoice` for `domain_acme::CreateInvoice`.
pub(crate) fn bare_name(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_named_by_its_last_segment() {
        assert_eq!(bare_name("domain_acme::CreateInvoice"), "CreateInvoice");
    }

    #[test]
    fn a_bare_name_is_its_own_name() {
        assert_eq!(bare_name("CreateInvoice"), "CreateInvoice");
    }
}
