//! [`query_operation`]: the kind of a query, read from its stages.

/// The kind of the query `body` is, for a metric's label and a span's `db.operation`.
///
/// A query is a pipeline of stages, and its kind is the stage that says what it does to the
/// database: a schema stage (`define`, `undefine`, `redefine`) or the first write stage
/// (`insert`, `put`, `update`, `delete`) when there is one, otherwise what it reads with
/// (`fetch`, then `reduce`, then `match`). Text with none of these is `other`. The label is one
/// of a closed set, never a word of the query.
pub(crate) fn query_operation(body: &str) -> &'static str {
    let mut reads = None;
    let mut rest = body;
    while let Some((word, after)) = next_statement_word(rest) {
        rest = after;
        let read = match word {
            "define" => return "define",
            "undefine" => return "undefine",
            "redefine" => return "redefine",
            "insert" => return "insert",
            "put" => return "put",
            "update" => return "update",
            "delete" => return "delete",
            "fetch" => (3, "fetch"),
            "reduce" => (2, "reduce"),
            "match" => (1, "match"),
            _ => continue,
        };
        if reads.is_none_or(|strongest| strongest < read) {
            reads = Some(read);
        }
    }
    reads.map_or("other", |(_, label)| label)
}

/// The first word of the next statement of `text`, and the text after that statement.
///
/// A stage's keyword is the first word of a statement; any other statement starts with a
/// variable, a label or a bracket, and its word is not a keyword.
fn next_statement_word(text: &str) -> Option<(&str, &str)> {
    let text = skip_blank(text);
    if text.is_empty() {
        return None;
    }
    let end = text
        .find(|c: char| !c.is_ascii_lowercase())
        .unwrap_or(text.len());
    Some((&text[..end], after_statement(&text[end..])))
}

/// `text` without the whitespace and the `#` comments it starts with.
fn skip_blank(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        if !text.starts_with('#') {
            return text;
        }
        text = text.split_once('\n').map_or("", |(_, after)| after);
    }
}

/// `text` after its first `;` that is in neither a string literal nor a comment.
fn after_statement(text: &str) -> &str {
    let mut quote = None;
    let mut escaped = false;
    let mut comment = false;
    for (at, c) in text.char_indices() {
        match quote {
            _ if comment => comment = c != '\n',
            Some(_) if escaped => escaped = false,
            Some(_) if c == '\\' => escaped = true,
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' => comment = true,
            None if c == ';' => return &text[at + 1..],
            None => {}
        }
    }
    ""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_is_named_by_how_it_answers() {
        assert_eq!(query_operation("match $p isa person;"), "match");
        assert_eq!(
            query_operation("match $p isa person; reduce $c = count;"),
            "reduce"
        );
        assert_eq!(
            query_operation("match $p isa person, has name $n; fetch { \"name\": $n };"),
            "fetch"
        );
    }

    #[test]
    fn a_write_is_named_by_its_first_write_stage() {
        assert_eq!(query_operation("insert $p isa person;"), "insert");
        assert_eq!(
            query_operation("match $p isa person, has id == $id;\ndelete $p;"),
            "delete"
        );
        assert_eq!(
            query_operation("match $p isa person; update $p has name == $n;"),
            "update"
        );
        assert_eq!(query_operation("put $p isa person, has id == $id;"), "put");
        assert_eq!(
            query_operation("match $p isa person; delete $p; insert $q isa person;"),
            "delete"
        );
    }

    #[test]
    fn a_schema_query_is_named_by_its_stage() {
        assert_eq!(
            query_operation("define entity person, owns name; attribute name, value string;"),
            "define"
        );
        assert_eq!(query_operation("undefine person;"), "undefine");
        assert_eq!(
            query_operation("redefine attribute name, value string;"),
            "redefine"
        );
    }

    #[test]
    fn a_keyword_inside_a_literal_or_a_comment_is_no_stage() {
        assert_eq!(
            query_operation("match $p has name \"x; delete $p;\"; select $p;"),
            "match"
        );
        assert_eq!(
            query_operation("# insert nothing; really\nmatch $p isa person; # delete; it\n"),
            "match"
        );
        assert_eq!(
            query_operation("match $p has name 'it\\'s; insert'; select $p;"),
            "match"
        );
    }

    #[test]
    fn text_with_no_stage_is_other_and_never_a_word_of_the_text() {
        assert_eq!(query_operation(""), "other");
        assert_eq!(query_operation("conflict"), "other");
        assert_eq!(query_operation("$p isa person;"), "other");
        assert_eq!(query_operation("inserted $p;"), "other");
    }

    #[test]
    fn a_statement_inside_a_block_is_skipped() {
        assert_eq!(
            query_operation("match $p isa person; not { $p has name $n; }; select $p;"),
            "match"
        );
    }
}
