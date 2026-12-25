//! A token stream read back as the TypeQL it was written as.
//!
//! Rust's lexer has already split the query into tokens. The text is put together again from
//! where each token stood: two tokens that touched are written touching, so `person-name`,
//! `isa!`, `==`, `@card(0..1)` and `2024-01-01` come out as they went in.
//!
//! What Rust's lexer cannot hand over, and so cannot be written in token form:
//! a `'single-quoted'` string, a `#` comment (`//` works), and a string with an escape Rust
//! refuses, such as `\b` or `\f`. `typeql!("…")` takes those as a string.

use proc_macro2::{Delimiter, Group, LineColumn, Spacing, Span, TokenStream, TokenTree};
use syn::{Error, Result};

/// The words after which a `{…}` is a label and not a value.
const LABEL_WORDS: [&str; 5] = ["isa", "has", "sub", "owns", "label"];

/// What a `{…}` stands for, read from where it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Position {
    /// The label of a type, or of an attribute type as `{Type::field}`: after `isa`, `isa!`,
    /// `has`, `sub`, `sub!`, `owns` or `label`, and after the `.` of a fetched attribute.
    Label,
    /// The name of a role, as `{Relation::role}`: before a `:`, and after `relates`.
    Role,
    /// The name of a function: before a `(`.
    Function,
    /// A Rust value that is what an attribute holds: after `has` and the attribute's type.
    /// Bound, and written as `== $value`, since a bare variable there would be the attribute
    /// itself.
    Owned,
    /// A Rust value, bound: everywhere else.
    Value,
}

/// One `{…}` of a query.
#[derive(Debug, Clone)]
pub(crate) struct Hole {
    pub(crate) position: Position,
    pub(crate) tokens: TokenStream,
    pub(crate) span: Span,
}

/// One piece of a lowered query, in order.
#[derive(Debug, Clone)]
pub(crate) enum Piece {
    Text(String),
    Hole(Hole),
}

/// What one token is to the text.
#[derive(Debug, Clone)]
enum Shape {
    Word(String),
    Punct(char, bool),
    Literal(String),
    Open(char),
    Close(char),
    Hole(TokenStream),
}

#[derive(Debug, Clone)]
struct Atom {
    shape: Shape,
    first: Span,
    last: Span,
}

impl Atom {
    const fn new(shape: Shape, span: Span) -> Self {
        Self {
            shape,
            first: span,
            last: span,
        }
    }

    /// Whether the compiler said where the token stood: a token written in the source has
    /// a place and a width, one a macro made up has neither.
    fn is_placed(&self) -> bool {
        let (start, end): (LineColumn, LineColumn) = (self.first.start(), self.last.end());
        start.line > 0 && start != end
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(&self.shape, Shape::Word(found) if found == word)
    }

    const fn is_punct(&self, punct: char) -> bool {
        matches!(self.shape, Shape::Punct(found, _) if found == punct)
    }
}

/// The pieces of the query written as `tokens`, and the name of every `$variable` in it.
pub(crate) fn lower(tokens: TokenStream) -> Result<(Vec<Piece>, Vec<String>)> {
    let mut atoms = Vec::new();
    flatten(tokens, &mut atoms)?;
    let mut pieces = Vec::new();
    let mut variables = Vec::new();
    let mut text = String::new();
    for (at, atom) in atoms.iter().enumerate() {
        if let Some(before) = at.checked_sub(1).and_then(|before| atoms.get(before)) {
            text.push_str(gap(before, atom));
            if before.is_punct('$')
                && let Shape::Word(name) = &atom.shape
            {
                variables.push(name.clone());
            }
        }
        match &atom.shape {
            Shape::Word(written) | Shape::Literal(written) => text.push_str(written),
            Shape::Punct(written, _) | Shape::Open(written) | Shape::Close(written) => {
                text.push(*written);
            }
            Shape::Hole(tokens) => {
                pieces.push(Piece::Text(std::mem::take(&mut text)));
                pieces.push(Piece::Hole(Hole {
                    position: position(&atoms, at),
                    tokens: tokens.clone(),
                    span: atom.first,
                }));
            }
        }
    }
    pieces.push(Piece::Text(text));
    Ok((pieces, variables))
}

/// Writes `tokens` to `atoms`, groups opened up.
fn flatten(tokens: TokenStream, atoms: &mut Vec<Atom>) -> Result<()> {
    for tree in tokens {
        match tree {
            TokenTree::Group(group) => flatten_group(&group, atoms)?,
            TokenTree::Ident(ident) => {
                let written = ident.to_string();
                if written.starts_with("r#") {
                    return Err(Error::new(ident.span(), "a raw identifier is not TypeQL"));
                }
                atoms.push(Atom::new(Shape::Word(written), ident.span()));
            }
            TokenTree::Punct(punct) => {
                refuse_punct(punct.as_char(), punct.span())?;
                let joint = punct.spacing() == Spacing::Joint;
                atoms.push(Atom::new(
                    Shape::Punct(punct.as_char(), joint),
                    punct.span(),
                ));
            }
            TokenTree::Literal(literal) => {
                let written = literal.to_string();
                refuse_literal(&written, literal.span())?;
                atoms.push(Atom::new(Shape::Literal(written), literal.span()));
            }
        }
    }
    Ok(())
}

fn flatten_group(group: &Group, atoms: &mut Vec<Atom>) -> Result<()> {
    let (open, close) = match group.delimiter() {
        // An invisible group is a macro's substituted fragment: its tokens stand for it.
        Delimiter::None => return flatten(group.stream(), atoms),
        Delimiter::Brace if is_hole(group) => {
            atoms.push(Atom {
                shape: Shape::Hole(group.stream()),
                first: group.span_open(),
                last: group.span_close(),
            });
            return Ok(());
        }
        Delimiter::Brace => ('{', '}'),
        Delimiter::Parenthesis => ('(', ')'),
        Delimiter::Bracket => ('[', ']'),
    };
    atoms.push(Atom::new(Shape::Open(open), group.span_open()));
    flatten(group.stream(), atoms)?;
    atoms.push(Atom::new(Shape::Close(close), group.span_close()));
    Ok(())
}

/// Whether a `{…}` is Rust written into the query, and not a block of TypeQL.
///
/// A block of TypeQL is empty, holds a `$variable` or a `;` at its top level, or starts as a
/// fetched object does, with `"key":`. Everything else is a hole.
fn is_hole(group: &Group) -> bool {
    let trees: Vec<TokenTree> = group.stream().into_iter().collect();
    let statement = trees.iter().any(
        |tree| matches!(tree, TokenTree::Punct(punct) if matches!(punct.as_char(), '$' | ';')),
    );
    let object = matches!(
        trees.as_slice(),
        [TokenTree::Literal(key), TokenTree::Punct(colon), ..]
            if key.to_string().starts_with('"') && colon.as_char() == ':'
    );
    !(trees.is_empty() || statement || object)
}

fn refuse_punct(punct: char, span: Span) -> Result<()> {
    let reason = match punct {
        '\'' => {
            "a single-quoted string cannot be written here: use double quotes, or hand the \
             query over as a string, `typeql!(\"…\")`"
        }
        '#' => "a `#` comment cannot be written here: use `//`",
        _ => return Ok(()),
    };
    Err(Error::new(span, reason))
}

fn refuse_literal(written: &str, span: Span) -> Result<()> {
    let plain = written.starts_with('"') || written.starts_with(|c: char| c.is_ascii_digit());
    if plain {
        return Ok(());
    }
    if written.starts_with('\'') {
        return refuse_punct('\'', span);
    }
    Err(Error::new(
        span,
        "TypeQL has strings in double quotes and numbers, and no other literal: hand a query \
         that needs one over as a string, `typeql!(\"…\")`",
    ))
}

/// What stands between two tokens: nothing when they touched, a line break when a line was
/// broken, a space otherwise.
fn gap(before: &Atom, after: &Atom) -> &'static str {
    if matches!(before.shape, Shape::Punct(_, true)) {
        return "";
    }
    if !before.is_placed() || !after.is_placed() {
        return guessed_gap(before, after);
    }
    let (end, start) = (before.last.end(), after.first.start());
    if (start.line, start.column) < (end.line, end.column) {
        // Tokens a macro made up under one span: they stand nowhere relative to each other.
        return guessed_gap(before, after);
    }
    if end == start {
        ""
    } else if start.line > end.line {
        "\n"
    } else {
        " "
    }
}

/// The gap between two tokens whose places are not known: the spacing a query is usually
/// written with. A hyphenated label cannot be told from a subtraction here.
fn guessed_gap(before: &Atom, after: &Atom) -> &'static str {
    let tight_after = matches!(
        before.shape,
        Shape::Open('(' | '[') | Shape::Punct('$' | '.' | '@', _)
    );
    let tight_before = matches!(
        after.shape,
        Shape::Close(')' | ']') | Shape::Punct(';' | ',' | '.' | ':', _)
    );
    let call = matches!(before.shape, Shape::Word(_)) && matches!(after.shape, Shape::Open('('));
    if tight_after || tight_before || call {
        ""
    } else {
        " "
    }
}

/// What the hole at `at` stands for.
fn position(atoms: &[Atom], at: usize) -> Position {
    let after = atoms.get(at + 1);
    if after.is_some_and(|atom| matches!(atom.shape, Shape::Open('('))) {
        return Position::Function;
    }
    if after.is_some_and(|atom| atom.is_punct(':')) {
        return Position::Role;
    }
    let back = |by: usize| at.checked_sub(by).and_then(|before| atoms.get(before));
    let Some(before) = back(1) else {
        return Position::Value;
    };
    if follows_owned_type(atoms, at) {
        return Position::Owned;
    }
    let exact = before.is_punct('!')
        && back(2).is_some_and(|word| word.is_word("isa") || word.is_word("sub"));
    if before.is_word("relates") {
        Position::Role
    } else if exact || before.is_punct('.') || LABEL_WORDS.iter().any(|word| before.is_word(word)) {
        Position::Label
    } else {
        Position::Value
    }
}

/// Whether the hole at `at` stands after `has` and a type: a hole, or a label, which may be
/// hyphenated.
fn follows_owned_type(atoms: &[Atom], at: usize) -> bool {
    let word =
        |at: usize| matches!(atoms.get(at), Some(atom) if matches!(atom.shape, Shape::Word(_)));
    let Some(mut named) = at.checked_sub(1) else {
        return false;
    };
    match atoms.get(named).map(|atom| &atom.shape) {
        Some(Shape::Hole(_)) => {}
        Some(Shape::Word(_)) => {
            while named >= 2 && atoms[named - 1].is_punct('-') && word(named - 2) {
                named -= 2;
            }
        }
        _ => return false,
    }
    named
        .checked_sub(1)
        .and_then(|before| atoms.get(before))
        .is_some_and(|before| before.is_word("has"))
}

#[cfg(test)]
mod tests {
    use std::str::FromStr as _;

    use super::*;

    /// The text of `source`, each hole written as `<position: tokens>`.
    fn lowered(source: &str) -> String {
        let tokens = TokenStream::from_str(source).expect("tokens");
        let (pieces, _) = lower(tokens).expect("lowered");
        pieces
            .iter()
            .map(|piece| match piece {
                Piece::Text(text) => text.clone(),
                Piece::Hole(hole) => format!("<{:?}: {}>", hole.position, hole.tokens),
            })
            .collect()
    }

    fn refused(source: &str) -> String {
        let tokens = TokenStream::from_str(source).expect("tokens");
        lower(tokens).expect_err("refused").to_string()
    }

    #[test]
    fn tokens_that_touched_are_written_touching() {
        for query in [
            "match $p isa! person, has person-name $n; $n == \"Ada\"; select $p, $n;",
            "match $p isa person, has birth-date >= 2024-01-01; sort $p desc; limit 10;",
            "match $t owns name @card(0..1); $t sub! thing;",
            "match let $c in colleagues($p); let $x = $a + 1; $e iid 0x1e00;",
            "match $e isa employment, links (employee: $p, employer: $c);",
            "match { $p has age $a; } or { not { $p has name $n; }; }; try { $p has x $x; };",
            "insert $p isa person, has name \"a \\\"quoted\\\" name\";",
            "match $p isa person; fetch { \"name\": $p.name, \"all\": { $p.* }, \"n\": [ $p.nick ] };",
            "match $p isa person; reduce $c = count groupby $p;",
            "match $p isa person; return { $p };",
        ] {
            assert_eq!(lowered(query), query);
        }
    }

    #[test]
    fn a_broken_line_stays_broken() {
        assert_eq!(
            lowered("match $p isa person;\n    select $p;"),
            "match $p isa person;\nselect $p;"
        );
    }

    #[test]
    fn a_rust_comment_is_no_part_of_the_query() {
        assert_eq!(
            lowered("match $p isa person; // everyone\nselect $p;"),
            "match $p isa person;\nselect $p;"
        );
    }

    #[test]
    fn a_hole_is_a_label_a_role_a_function_or_a_value_by_where_it_stands() {
        assert_eq!(
            lowered("match $p isa {Person}, has {Person::name} $n; $n == {name};"),
            "match $p isa <Label: Person>, has <Label: Person :: name> $n; $n == <Value: name>;"
        );
        assert_eq!(
            lowered("match $p isa! {Person}; $t sub! {Animal}; $t label {Person};"),
            "match $p isa! <Label: Person>; $t sub! <Label: Animal>; $t label <Label: Person>;"
        );
        assert_eq!(
            lowered(
                "match $e links ({Employment::employee}: $p); $r relates {Employment::employer};"
            ),
            "match $e links (<Role: Employment :: employee>: $p); $r relates <Role: Employment :: employer>;"
        );
        assert_eq!(
            lowered("match let $c in {colleagues}({id}); fetch { \"n\": $c.{Person::name} };"),
            "match let $c in <Function: colleagues>(<Value: id>); fetch { \"n\": $c.<Label: Person :: name> };"
        );
        assert_eq!(
            lowered("match $p has age {limits.max + 1}; $p has name {(names[0]).clone()};"),
            "match $p has age <Owned: limits . max + 1>; $p has name <Owned: (names [0]) . clone ()>;"
        );
    }

    #[test]
    fn a_value_after_has_and_its_type_is_what_the_attribute_holds() {
        assert_eq!(
            lowered("insert $p has {Person::age} {age}, has person-name {name}, has nick {nick};"),
            "insert $p has <Label: Person :: age> <Owned: age>, has person-name <Owned: name>, \
             has nick <Owned: nick>;"
        );
        assert_eq!(
            lowered("match $p has {Person::age} == {age}; $p has name $n; $n == {name};"),
            "match $p has <Label: Person :: age> == <Value: age>; $p has name $n; $n == <Value: name>;"
        );
    }

    #[test]
    fn a_block_of_typeql_is_not_a_hole() {
        let query =
            "match { $a isa x; } or { $b isa y; }; not { $c isa z; }; fetch { \"k\": \"v\" };";
        assert_eq!(lowered(query), query);
        assert_eq!(
            lowered("match $p isa x; fetch { };"),
            "match $p isa x; fetch { };"
        );
    }

    #[test]
    fn the_variables_of_the_query_are_listed() {
        let tokens = TokenStream::from_str("match $p isa person, has name $n; select $p;");
        let (_, variables) = lower(tokens.expect("tokens")).expect("lowered");
        assert_eq!(variables, ["p", "n", "p"]);
    }

    #[test]
    fn what_rust_cannot_tokenise_as_typeql_is_refused_with_the_way_out() {
        assert!(refused("match $p has initial 'A';").contains("single-quoted"));
        assert!(refused("match $p has name 'Ada;").contains("single-quoted"));
        assert!(refused("match $p isa person; # everyone").contains("`//`"));
        assert!(refused("match $p has name r\"Ada\";").contains("typeql!(\"…\")"));
        assert!(refused("match $p isa r#type;").contains("raw identifier"));
    }
}
