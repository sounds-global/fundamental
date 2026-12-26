use super::slot_mark::SlotMark;

/// A slot of a document: its key, and where its two marks sit among the document's marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SlotSpan {
    /// The slot's key.
    pub(crate) key: String,
    /// The index of its opening mark.
    pub(crate) open: usize,
    /// The index of its closing mark.
    pub(crate) close: usize,
}

impl SlotSpan {
    /// The slots a page is nested in, outermost first, from a document's marks in order.
    ///
    /// The chain is the first slot of the document and each first slot inside the one before:
    /// the layouts, then the page. A slot that is never closed ends the chain before it, so a
    /// document cut short gives a shorter chain rather than a wrong one.
    pub(crate) fn chain(marks: &[SlotMark]) -> Vec<Self> {
        let mut opened: Vec<(String, usize, Option<usize>)> = Vec::new();
        let mut descending = true;
        for (index, mark) in marks.iter().enumerate() {
            match mark {
                SlotMark::Open(key) if descending => opened.push((key.clone(), index, None)),
                SlotMark::Open(_) => {}
                SlotMark::Close(key) => {
                    descending = false;
                    opened
                        .iter_mut()
                        .rev()
                        .find(|(open_key, _, close)| open_key == key && close.is_none())
                        .into_iter()
                        .for_each(|(_, _, close)| *close = Some(index));
                }
            }
        }
        opened
            .into_iter()
            .map_while(|(key, open, close)| close.map(|close| Self { key, open, close }))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{SlotMark, SlotSpan};

    fn open(key: &str) -> SlotMark {
        SlotMark::Open(key.to_owned())
    }

    fn close(key: &str) -> SlotMark {
        SlotMark::Close(key.to_owned())
    }

    fn keys(chain: &[SlotSpan]) -> Vec<&str> {
        chain.iter().map(|span| span.key.as_str()).collect()
    }

    #[test]
    fn nested_slots_are_a_chain_from_the_outermost_in() {
        let marks = [
            open("root"),
            open("team"),
            open("page"),
            close("page"),
            close("team"),
            close("root"),
        ];

        let chain = SlotSpan::chain(&marks);

        assert_eq!(keys(&chain), ["root", "team", "page"]);
        assert_eq!((chain[0].open, chain[0].close), (0, 5));
        assert_eq!((chain[2].open, chain[2].close), (2, 3));
    }

    #[test]
    fn a_slot_beside_the_chain_is_not_part_of_it() {
        let marks = [
            open("root"),
            open("page"),
            close("page"),
            open("aside"),
            close("aside"),
            close("root"),
            open("footer"),
            close("footer"),
        ];

        assert_eq!(keys(&SlotSpan::chain(&marks)), ["root", "page"]);
    }

    #[test]
    fn a_document_with_no_marks_has_no_chain() {
        assert!(SlotSpan::chain(&[]).is_empty());
    }

    #[test]
    fn a_slot_never_closed_ends_the_chain_before_it() {
        let marks = [open("root"), open("page"), close("root")];

        assert_eq!(keys(&SlotSpan::chain(&marks)), ["root"]);
        assert!(SlotSpan::chain(&[open("root"), open("page"), close("page")]).is_empty());
    }

    #[test]
    fn a_closing_mark_ahead_of_every_slot_leaves_no_chain() {
        let marks = [close("stray"), open("root"), close("root")];

        assert!(SlotSpan::chain(&marks).is_empty());
    }
}
