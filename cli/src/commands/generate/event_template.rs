//! Rendering of a generated event source file.

use super::{EventSubject, ItemName};

/// The domain crate's `src/events/<snake>.rs` source for `name`: the `<Pascal>` message type,
/// bound to `subject`, that its publishers send and its subscribers take.
///
/// The type is `pub` so an app's `mount_messages!` and its `#[subscribe]` handlers can name it;
/// its fields start empty, with what belongs there spelled out.
pub(super) fn event_template(name: &ItemName, subject: &EventSubject) -> String {
    let (snake, pascal, subject) = (name.snake(), name.pascal(), subject.as_str());
    format!(
        "//! The `{pascal}` event: the payload its publishers send and its subscribers take.\n\n\
         use fundamental::nats::Message;\n\
         use serde::{{Deserialize, Serialize}};\n\n\
         /// The `{snake}` event, published on `{subject}`.\n\
         #[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Message)]\n\
         #[subject = \"{subject}\"]\n\
         pub struct {pascal} {{\n\
         \x20   // The payload's fields: what a subscriber needs to act on the event.\n\
         }}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed() -> ItemName {
        ItemName::parse("order_placed").unwrap()
    }

    fn source_on(subject: Option<&str>) -> String {
        let name = placed();
        event_template(&name, &EventSubject::resolve(subject, &name).unwrap())
    }

    #[test]
    fn the_event_is_a_public_type_named_in_pascal_case() {
        let src = source_on(None);
        assert!(src.contains("pub struct OrderPlaced {"), "{src}");
    }

    #[test]
    fn the_event_derives_message_and_its_wire_format() {
        let src = source_on(None);
        assert!(
            src.contains("#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Message)]"),
            "{src}"
        );
    }

    #[test]
    fn the_event_is_bound_to_its_subject() {
        let src = source_on(Some("shop.orders.placed"));
        assert!(
            src.contains("#[subject = \"shop.orders.placed\"]\npub struct OrderPlaced {"),
            "{src}"
        );
    }

    #[test]
    fn the_generated_source_parses() {
        syn::parse_file(&source_on(None)).expect("generated event source must parse");
    }

    #[test]
    fn the_file_holds_no_gate_of_its_own() {
        assert!(!source_on(None).contains("cfg"));
    }
}
