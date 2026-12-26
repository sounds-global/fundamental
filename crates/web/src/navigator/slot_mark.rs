/// One of the two comments a slot is written between, as a navigator reads it from a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SlotMark {
    /// `<!--slot:KEY-->`, where the slot with this key starts.
    Open(String),
    /// `<!--/slot:KEY-->`, where it ends.
    Close(String),
}

impl SlotMark {
    /// The mark a comment with this text is, when it is one.
    pub(crate) fn parse(comment: &str) -> Option<Self> {
        if let Some(key) = comment.strip_prefix("/slot:") {
            return Some(Self::Close(key.to_owned()));
        }
        comment
            .strip_prefix("slot:")
            .map(|key| Self::Open(key.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::SlotMark;

    #[test]
    fn a_slot_comment_is_read_as_the_mark_it_is() {
        assert_eq!(
            SlotMark::parse("slot:00ff"),
            Some(SlotMark::Open("00ff".to_owned()))
        );
        assert_eq!(
            SlotMark::parse("/slot:00ff"),
            Some(SlotMark::Close("00ff".to_owned()))
        );
    }

    #[test]
    fn any_other_comment_is_no_mark() {
        assert_eq!(SlotMark::parse(" a note "), None);
        assert_eq!(SlotMark::parse("slots"), None);
        assert_eq!(SlotMark::parse(""), None);
    }
}
