//! [`ModuleCheck`]: how a module-declaration helper decided whether a module file declares a
//! line.

/// How a module-declaration helper decided whether a
/// [`ModuleSource`](crate::helpers::ModuleSource) declares a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModuleCheck {
    /// A top-level item of the declared name, in whatever form.
    ItemScan,
    /// The whole line, trimmed.
    WholeLine,
}

impl ModuleCheck {
    /// The name the log records the check under.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::ItemScan => "item scan",
            Self::WholeLine => "whole line",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_item_scan_is_logged_as_item_scan() {
        assert_eq!(ModuleCheck::ItemScan.as_str(), "item scan");
    }

    #[test]
    fn the_whole_line_check_is_logged_as_whole_line() {
        assert_eq!(ModuleCheck::WholeLine.as_str(), "whole line");
    }
}
