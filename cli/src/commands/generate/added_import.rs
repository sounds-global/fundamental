//! [`added_import`]: a source file with one more `use` line beside its other imports.

/// `source` with the line `import`, such as `use domain_acme::CreateInvoice;`, added beside its
/// imports, or `None` when a line of `source` is that import already.
///
/// The line goes after the file's last top-level `use` statement; in a file with none, after its
/// inner doc comment and inner attributes, followed by a blank line before what comes next.
pub(crate) fn added_import(source: &str, import: &str) -> Option<String> {
    let lines: Vec<&str> = source.lines().collect();
    if lines.iter().any(|line| line.trim() == import) {
        return None;
    }
    let mut out: Vec<&str> = Vec::with_capacity(lines.len() + 2);
    match last_use_end(&lines) {
        Some(end) => {
            out.extend(&lines[..=end]);
            out.push(import);
            out.extend(&lines[end + 1..]);
        }
        None => {
            let header = lines
                .iter()
                .take_while(|line| line.starts_with("//!") || line.starts_with("#!["))
                .count();
            let at = header
                + lines[header..]
                    .iter()
                    .take_while(|line| line.trim().is_empty())
                    .count();
            out.extend(&lines[..at]);
            out.push(import);
            if lines.get(at).is_some_and(|line| !line.trim().is_empty()) {
                out.push("");
            }
            out.extend(&lines[at..]);
        }
    }
    let mut text = out.join("\n");
    if source.ends_with('\n') || source.is_empty() {
        text.push('\n');
    }
    Some(text)
}

/// The index of the line that ends the last top-level `use` statement of `lines`: one that
/// starts the line, unindented, and ends at the first line after it closing with `;`.
fn last_use_end(lines: &[&str]) -> Option<usize> {
    let start = lines.iter().rposition(|line| line.starts_with("use "))?;
    lines[start..]
        .iter()
        .position(|line| line.trim_end().ends_with(';'))
        .map(|offset| start + offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMPORT: &str = "use domain_acme::CreateInvoice;";

    #[test]
    fn the_import_follows_the_last_use_statement() {
        let source = "//! app\n\nuse a::B;\nuse c::D;\n\nfundamental::mount_actions! {}\n";
        assert_eq!(
            added_import(source, IMPORT).as_deref(),
            Some(
                "//! app\n\nuse a::B;\nuse c::D;\nuse domain_acme::CreateInvoice;\n\nfundamental::mount_actions! {}\n"
            )
        );
    }

    #[test]
    fn the_import_follows_a_use_statement_written_over_several_lines() {
        let source = "use a::{\n    B,\n    C,\n};\nfn x() {}\n";
        assert_eq!(
            added_import(source, IMPORT).as_deref(),
            Some("use a::{\n    B,\n    C,\n};\nuse domain_acme::CreateInvoice;\nfn x() {}\n")
        );
    }

    #[test]
    fn a_file_without_imports_gets_one_after_its_inner_doc_comment() {
        let source = "//! app\n//! more\n\n#[cfg(feature = \"hydrate\")]\ninclude!(\"x\");\n";
        assert_eq!(
            added_import(source, IMPORT).as_deref(),
            Some(
                "//! app\n//! more\n\nuse domain_acme::CreateInvoice;\n\n#[cfg(feature = \"hydrate\")]\ninclude!(\"x\");\n"
            )
        );
    }

    #[test]
    fn a_file_without_a_header_or_imports_gets_one_at_its_top() {
        assert_eq!(
            added_import("fundamental::mount_actions! {}\n", IMPORT).as_deref(),
            Some("use domain_acme::CreateInvoice;\n\nfundamental::mount_actions! {}\n")
        );
    }

    #[test]
    fn an_indented_use_is_not_taken_for_a_top_level_import() {
        let source = "fn x() {}\n\nmod tests {\n    use super::*;\n}\n";
        assert_eq!(
            added_import(source, IMPORT).as_deref(),
            Some(
                "use domain_acme::CreateInvoice;\n\nfn x() {}\n\nmod tests {\n    use super::*;\n}\n"
            )
        );
    }

    #[test]
    fn an_import_already_written_is_not_added_again() {
        let source = "use domain_acme::CreateInvoice;\n\nfundamental::mount_actions! {}\n";
        assert_eq!(added_import(source, IMPORT), None);
    }
}
