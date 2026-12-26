use std::collections::HashSet;

use web_sys::{Document, Element};

use super::navigation_error::{NavigationError, told};

/// The head elements that say something of the page rather than run something: its
/// description, canonical address, alternates, share card, structured data and stylesheets.
///
/// A `rel="prefetch"` link is left out: a script of the page puts those in, and no document
/// carries one.
const DESCRIPTIVE: &str =
    "meta, link:not([rel=\"prefetch\"]), script[type=\"application/ld+json\"]";

/// A page's own module script, which runs once however often its address is named.
const MODULE: &str = "script[type=\"module\"][src]";

/// The attributes of the root element a document writes for its page.
const ROOT_ATTRIBUTES: [&str; 2] = ["lang", "dir"];

/// Makes the head of the page on screen say what the head of `incoming` says.
///
/// The title is set; each descriptive element the incoming head lacks is taken out and each
/// one only it has is put in, compared as written, so what both pages share (the shell's
/// stylesheets, the bundle's preloads) is never touched and never loads again. A module
/// script the incoming page names and this one has not run is started. The root element takes
/// the incoming page's language and direction. Nothing else in the head runs or moves.
///
/// # Errors
/// [`NavigationError::Dom`] when either document has no head, or the browser refuses a change.
pub(crate) fn update_head(document: &Document, incoming: &Document) -> Result<(), NavigationError> {
    let head = document
        .head()
        .ok_or_else(|| NavigationError::Dom("the page on screen has no head".to_owned()))?;
    let incoming_head = incoming
        .head()
        .ok_or_else(|| NavigationError::Dom("the incoming document has no head".to_owned()))?;
    document.set_title(&incoming.title());

    let here = elements(&head, DESCRIPTIVE)?;
    let there = elements(&incoming_head, DESCRIPTIVE)?;
    let kept: HashSet<String> = there.iter().map(Element::outer_html).collect();
    let had: HashSet<String> = here.iter().map(Element::outer_html).collect();
    for gone in here.iter().filter(|el| !kept.contains(&el.outer_html())) {
        gone.remove();
    }
    for new in there.iter().filter(|el| !had.contains(&el.outer_html())) {
        head.append_child(new)
            .map_err(|error| NavigationError::Dom(told(&error)))?;
    }

    for module in elements(&incoming_head, MODULE)? {
        start_module(document, &head, &module)?;
    }

    if let (Some(root), Some(incoming_root)) =
        (document.document_element(), incoming.document_element())
    {
        for name in ROOT_ATTRIBUTES {
            let set = match incoming_root.get_attribute(name) {
                Some(value) => root.set_attribute(name, &value),
                None => root.remove_attribute(name),
            };
            set.map_err(|error| NavigationError::Dom(told(&error)))?;
        }
    }
    Ok(())
}

/// The elements of `head` that match `selector`, in order.
fn elements(head: &Element, selector: &str) -> Result<Vec<Element>, NavigationError> {
    let found = head
        .query_selector_all(selector)
        .map_err(|error| NavigationError::Dom(told(&error)))?;
    Ok((0..found.length())
        .filter_map(|index| found.item(index))
        .filter_map(|node| wasm_bindgen::JsCast::dyn_into::<Element>(node).ok())
        .collect())
}

/// Starts the module script `module` names, unless the page on screen already carries it.
///
/// A script that arrives in a parsed document never runs, so it is made again here with the
/// same attributes.
fn start_module(
    document: &Document,
    head: &Element,
    module: &Element,
) -> Result<(), NavigationError> {
    let Some(src) = module.get_attribute("src") else {
        return Ok(());
    };
    let carried = elements(head, MODULE)?
        .iter()
        .any(|script| script.get_attribute("src").as_deref() == Some(src.as_str()));
    if carried {
        return Ok(());
    }
    let script = document
        .create_element("script")
        .map_err(|error| NavigationError::Dom(told(&error)))?;
    for name in module.get_attribute_names().iter() {
        let Some(name) = name.as_string() else {
            continue;
        };
        if let Some(value) = module.get_attribute(&name) {
            script
                .set_attribute(&name, &value)
                .map_err(|error| NavigationError::Dom(told(&error)))?;
        }
    }
    head.append_child(&script)
        .map_err(|error| NavigationError::Dom(told(&error)))?;
    Ok(())
}
