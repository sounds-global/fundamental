use web_sys::{Document, Node};

use super::navigation_error::{NavigationError, told};
use super::slot_mark::SlotMark;
use super::slot_span::SlotSpan;

/// `NodeFilter.SHOW_COMMENT`: a walk that visits comments only.
const SHOW_COMMENT: u32 = 0x80;

/// A slot of a document, by the two comments it is written between.
pub(crate) struct PageSlot {
    /// The slot's key.
    pub(crate) key: String,
    /// The comment the slot starts at.
    pub(crate) open: Node,
    /// The comment it ends at.
    pub(crate) close: Node,
}

impl PageSlot {
    /// The slots the page of `document` is nested in, outermost first.
    ///
    /// # Errors
    /// [`NavigationError::Dom`] when the document has no body or cannot be walked.
    pub(crate) fn chain(document: &Document) -> Result<Vec<Self>, NavigationError> {
        let body = document
            .body()
            .ok_or_else(|| NavigationError::Dom("the document has no body".to_owned()))?;
        let walker = document
            .create_tree_walker_with_what_to_show(&body, SHOW_COMMENT)
            .map_err(|error| NavigationError::Dom(told(&error)))?;
        let mut marks = Vec::new();
        let mut comments = Vec::new();
        while let Some(comment) = walker
            .next_node()
            .map_err(|error| NavigationError::Dom(told(&error)))?
        {
            if let Some(mark) = comment.node_value().as_deref().and_then(SlotMark::parse) {
                marks.push(mark);
                comments.push(comment);
            }
        }
        Ok(SlotSpan::chain(&marks)
            .into_iter()
            .map(|span| Self {
                key: span.key,
                open: comments[span.open].clone(),
                close: comments[span.close].clone(),
            })
            .collect())
    }

    /// The slot's nodes in order, its two comments included.
    ///
    /// # Errors
    /// [`NavigationError::Dom`] when the closing comment is not a later sibling of the opening
    /// one, which a parser makes of a slot written across an element's end.
    pub(crate) fn nodes(&self) -> Result<Vec<Node>, NavigationError> {
        let mut nodes = vec![self.open.clone()];
        let mut at = self.open.clone();
        while !at.is_same_node(Some(&self.close)) {
            at = at.next_sibling().ok_or_else(|| {
                NavigationError::Dom(format!(
                    "the slot {} does not end beside where it starts",
                    self.key
                ))
            })?;
            nodes.push(at.clone());
        }
        Ok(nodes)
    }
}
