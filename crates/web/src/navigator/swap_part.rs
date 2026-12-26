use js_sys::{Function, Reflect};
use tracing::debug;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Document, Element, Node, Window};

use super::navigation_error::{NavigationError, told};
use super::page_slot::PageSlot;
use super::swap_depth::swap_depth;

/// The island bootstrap's entry that disposes the islands of a part about to leave the page.
const DISPOSE_WITHIN: &str = "__disposeWithin";

/// Puts the part of `incoming` that differs from the page on screen in its place, and answers
/// the elements put in, whose islands are not alive yet.
///
/// The part is the outermost slot whose key the two pages do not share, comments included, so
/// every layout around it stays as it is, with its islands and their state. Two pages that
/// share no slot swap the whole body. The islands of what leaves are disposed first.
///
/// # Errors
/// [`NavigationError::Dom`] when either document cannot be read as slots, when the bootstrap's
/// dispose entry is missing, or when the browser refuses a move.
pub(crate) fn swap_part(
    window: &Window,
    document: &Document,
    incoming: &Document,
) -> Result<Vec<Element>, NavigationError> {
    let on_screen = PageSlot::chain(document)?;
    let arriving = PageSlot::chain(incoming)?;
    let here: Vec<&str> = on_screen.iter().map(|slot| slot.key.as_str()).collect();
    let there: Vec<&str> = arriving.iter().map(|slot| slot.key.as_str()).collect();
    let depth = swap_depth(&here, &there);
    debug!(
        ?here,
        ?there,
        ?depth,
        "a navigation swaps a part of the page"
    );
    let (leaving, entering, parent, before) = match depth {
        Some(depth) => {
            let leaving = on_screen[depth].nodes()?;
            let parent = on_screen[depth].open.parent_node().ok_or_else(|| {
                NavigationError::Dom("the slot on screen has no parent".to_owned())
            })?;
            let before = on_screen[depth].close.next_sibling();
            (leaving, arriving[depth].nodes()?, parent, before)
        }
        None => {
            let body = body_of(document)?;
            let entering = children_of(&body_of(incoming)?);
            (children_of(&body), entering, body, None)
        }
    };
    dispose(window, &leaving)?;
    for node in &leaving {
        parent
            .remove_child(node)
            .map_err(|error| NavigationError::Dom(told(&error)))?;
    }
    for node in &entering {
        parent
            .insert_before(node, before.as_ref())
            .map_err(|error| NavigationError::Dom(told(&error)))?;
    }
    Ok(entering
        .into_iter()
        .filter_map(|node| node.dyn_into::<Element>().ok())
        .collect())
}

/// The body of `document`.
fn body_of(document: &Document) -> Result<Node, NavigationError> {
    document
        .body()
        .map(Into::into)
        .ok_or_else(|| NavigationError::Dom("the document has no body".to_owned()))
}

/// The child nodes of `parent`, in order.
fn children_of(parent: &Node) -> Vec<Node> {
    let children = parent.child_nodes();
    (0..children.length())
        .filter_map(|index| children.item(index))
        .collect()
}

/// Disposes the islands of every element among `nodes`, through the bootstrap's entry.
fn dispose(window: &Window, nodes: &[Node]) -> Result<(), NavigationError> {
    let entry: Function = Reflect::get(window, &JsValue::from_str(DISPOSE_WITHIN))
        .ok()
        .and_then(|entry| entry.dyn_into().ok())
        .ok_or_else(|| NavigationError::Dom(format!("the page offers no `{DISPOSE_WITHIN}`")))?;
    for element in nodes.iter().filter_map(|node| node.dyn_ref::<Element>()) {
        entry
            .call1(&JsValue::NULL, element)
            .map_err(|error| NavigationError::Dom(told(&error)))?;
    }
    Ok(())
}
