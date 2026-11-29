//! `mount_messages!` takes a message by its path in another module, as an app names the
//! messages a domain crate declares.

use fundamental_macros::mount_messages;
use fundamental_nats::Message;
use serde::{Deserialize, Serialize};

mod events {
    use super::{Deserialize, Message, Serialize};

    #[derive(Serialize, Deserialize, Message)]
    #[subject = "shop.orders.placed"]
    pub struct OrderPlaced {
        pub order_id: String,
    }
}

mount_messages! { self::events::OrderPlaced }

#[test]
fn a_message_mounted_by_its_path_is_described_by_its_subject() {
    let subjects: Vec<_> = describe_messages().iter().map(|d| d.subject).collect();
    assert_eq!(subjects, ["shop.orders.placed"]);
}
