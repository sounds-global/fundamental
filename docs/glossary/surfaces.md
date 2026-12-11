# Surfaces

The App value and the ways an app is reached: the HTTP core, the API, rendered web pages, the
native shell, WebSockets and introspection. The terms below are the ones a page's server render
carries for client navigation.

## Language

### Navigation

**Slot**:
A region of a page that belongs to one layout, or to the page itself, marked by a pair of HTML comments around its children. A slot is a boundary in the markup, not an element, so it adds nothing to the element tree.
_Avoid_: wrapper, outlet, container

**Slot key**:
The opaque identity of a **Slot**: the layout (or, for the innermost slot, the route) together with the concrete URL prefix it applies at, captured segments filled in. The query string is not part of it, and it holds no source file path.
_Avoid_: slot id, layout id

**Navigation render**:
The answer to a request that carries the navigation request header: a whole document, the same as a page load but fully resolved, with no serialised resource data. It is not a part of a page; a client compares its **Slot key**s with those of the page on screen.
_Avoid_: fragment, partial, page fragment
