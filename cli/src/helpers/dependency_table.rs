//! [`DependencyTable`]: the table of a crate's `Cargo.toml` a dependency is listed in.

use crate::helpers::OFF_WASM;

/// The table of a crate's manifest a dependency is listed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum DependencyTable {
    /// `[dependencies]`: built for every target.
    Everywhere,
    /// `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`: built off the browser only.
    OffWasm,
    /// `[build-dependencies]`: built for the crate's build script.
    Build,
}

impl DependencyTable {
    /// The table's header line, as a manifest spells it: `[build-dependencies]`.
    pub(crate) fn header(self) -> String {
        match self {
            Self::Everywhere => "[dependencies]".to_owned(),
            Self::OffWasm => format!("[target.'{OFF_WASM}'.dependencies]"),
            Self::Build => "[build-dependencies]".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_off_wasm_header_names_the_cfg_as_a_literal_string() {
        assert_eq!(
            DependencyTable::OffWasm.header(),
            "[target.'cfg(not(target_arch = \"wasm32\"))'.dependencies]"
        );
    }

    #[test]
    fn the_build_header_is_the_build_dependencies_table() {
        assert_eq!(DependencyTable::Build.header(), "[build-dependencies]");
    }
}
