# Surfaces

The App value and the ways an app is reached: the HTTP core, the API, rendered web pages, the
native shell, WebSockets and introspection. The terms below are the ones the navigator brings.

## Language

### Navigation

**Navigator**:
Fundamental's own client navigation, on by default for every app with nothing to write. It asks the server for the next page and changes only what differs between that page and the one on screen.
_Avoid_: client router, islands router

**Slot**:
A region of a page that belongs to one layout, or to the page itself, marked by a pair of HTML comments around its children. A slot is a boundary in the markup, not an element, so it adds nothing to the element tree.
_Avoid_: wrapper, outlet, container

**Slot key**:
The opaque identity of a **Slot**: the layout (or, for the innermost slot, the route) together with the concrete URL prefix it applies at, captured segments filled in. The query string is not part of it, and it holds no source file path.
_Avoid_: slot id, layout id

**Shell**:
Everything outside the deepest **Slot** that the page on screen and the next page share. The **Navigator** keeps its nodes mounted and only patches what differs.
_Avoid_: chrome, frame, layout (a layout is the function; the shell is what stays on screen)

**Navigation render**:
The answer to a request that carries the navigation request header: a whole document, the same as a page load but fully resolved, with no serialised resource data. It is not a part of a page; the **Navigator** compares its **Slot key**s with those of the page on screen.
_Avoid_: fragment, partial, page fragment

### Changing the page

**Swap**:
Replacing the nodes between a **Slot**'s boundaries with those of the **Navigation render**. The islands that leave are disposed and the islands that arrive are hydrated, so a swap replaces the nodes.
_Avoid_: replace, remount

**Patch**:
Bringing a kept part of the page in line with the **Navigation render**, node by node, writing only what changed. A patch keeps the nodes, so scroll, focus and an island's state survive.
_Avoid_: morph, diff, update
