//! [`lines_at_level`]: the lines of captured logs logged at one level.

/// The lines of `logs` logged at `level` (`"DEBUG"`, `"ERROR"`, ...), joined by newlines, for a
/// test that checks a span was opened at that level.
pub(crate) fn lines_at_level(logs: &str, level: &str) -> String {
    logs.lines()
        .filter(|line| line.contains(level))
        .collect::<Vec<_>>()
        .join("\n")
}
