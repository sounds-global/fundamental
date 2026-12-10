//! [`surface_names`]: surfaces as the developer names them, for a section title, a variable or an
//! error.

use crate::Surface;

/// The names of `surfaces`, in their order, joined by `separator`.
pub(crate) fn surface_names(surfaces: &[Surface], separator: &str) -> String {
    surfaces
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(separator)
}

#[cfg(test)]
mod tests {
    use super::surface_names;
    use crate::Surface;

    #[test]
    fn surface_names_are_joined_by_the_separator_given() {
        assert_eq!(
            surface_names(&[Surface::Web, Surface::Api], ", "),
            "web, api"
        );
    }
}
