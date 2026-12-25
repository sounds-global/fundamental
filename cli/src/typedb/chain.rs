//! [`layout_chain`]: a method chain laid out as `rustfmt` lays it out.

/// The widest chain `rustfmt` keeps on one line (its `chain_width`).
const CHAIN_WIDTH: usize = 60;

/// The widest line `rustfmt` writes (its `max_width`).
const MAX_WIDTH: usize = 100;

/// `chain`, a receiver and its method calls written on one line, as the lines `rustfmt` gives
/// it at `indent` spaces: one line when it is short, else the receiver and each call on a line
/// of its own, the calls one level deeper. Every line ends with a newline.
pub(crate) fn layout_chain(chain: &str, indent: usize) -> String {
    let pad = " ".repeat(indent);
    if chain.len() <= CHAIN_WIDTH && indent + chain.len() <= MAX_WIDTH {
        return format!("{pad}{chain}\n");
    }
    let mut links = links(chain).into_iter();
    let mut out = format!("{pad}{}\n", links.next().unwrap_or_default());
    for call in links {
        out.push_str(&format!("{pad}    {call}\n"));
    }
    out
}

/// The receiver of `chain`, then each `.call(…)` of it: split before every `.` that is inside
/// no bracket.
fn links(chain: &str) -> Vec<&str> {
    let mut links = Vec::new();
    let (mut depth, mut start) = (0_usize, 0_usize);
    for (at, character) in chain.char_indices() {
        match character {
            '(' | '[' | '<' | '{' => depth += 1,
            ')' | ']' | '>' | '}' => depth = depth.saturating_sub(1),
            '.' if depth == 0 && at > start => {
                links.push(chain.get(start..at).unwrap_or_default());
                start = at;
            }
            _ => {}
        }
    }
    links.push(chain.get(start..).unwrap_or_default());
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_chain_stays_on_one_line() {
        assert_eq!(
            layout_chain("schema.entity::<Person>()", 4),
            "    schema.entity::<Person>()\n"
        );
    }

    #[test]
    fn a_receiver_alone_is_one_line() {
        assert_eq!(layout_chain("schema", 4), "    schema\n");
    }

    #[test]
    fn a_long_chain_puts_each_call_on_its_own_line_one_level_deeper() {
        let chain = "schema.entity::<Person>().entity::<Company>().relation::<Employment>()";
        assert_eq!(
            layout_chain(chain, 4),
            "    schema\n        .entity::<Person>()\n        .entity::<Company>()\n        .relation::<Employment>()\n"
        );
    }

    #[test]
    fn a_dot_inside_a_call_does_not_split_it() {
        let chain =
            "schema.renamed(\"person.old\", \"person\").entity::<Person>().entity::<Company>()";
        assert_eq!(
            links(chain),
            [
                "schema",
                ".renamed(\"person.old\", \"person\")",
                ".entity::<Person>()",
                ".entity::<Company>()"
            ]
        );
    }
}
