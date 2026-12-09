//! The `names.lock` file: its name and its line format.

mod line;
mod recorded;

pub use line::line;
pub use recorded::{RefusedLine, recorded};

/// The committed file, beside the app crate's `Cargo.toml`.
pub const FILE: &str = "names.lock";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_named_names_lock() {
        assert_eq!(FILE, "names.lock");
    }
}
