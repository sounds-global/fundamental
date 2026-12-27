//! [`PresenceIdentity`]: who a connection is shown as to the others on a document.

use serde_json::{Value, json};

/// The id, the name and the colour the others see beside a cursor. The app gives one for a
/// principal through [`DocumentIdentities`](crate::hub::DocumentIdentities); what a client
/// says about itself is never shown.
///
/// # Example
/// ```rust
/// use fundamental_yrs::hub::PresenceIdentity;
///
/// let ada = PresenceIdentity::new("user-1", "Ada", "#c2185b");
/// assert_eq!(ada.name(), "Ada");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresenceIdentity {
    id: String,
    name: String,
    colour: String,
}

impl PresenceIdentity {
    /// An identity: the app's own `id` of the person, the `name` to show and the `colour` of
    /// the cursor, as CSS reads a colour.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>, colour: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            colour: colour.into(),
        }
    }

    /// The app's id of the person; the same for every connection of one person.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The name shown beside the cursor.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The colour of the cursor.
    #[must_use]
    pub fn colour(&self) -> &str {
        &self.colour
    }

    /// The identity as the `user` of an awareness state, with the `name` and `color` Yjs
    /// editors read there.
    pub(crate) fn as_user(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "color": self.colour })
    }
}

#[cfg(test)]
mod tests {
    use super::PresenceIdentity;
    use serde_json::json;

    #[test]
    fn an_identity_is_the_user_a_yjs_editor_reads() {
        let ada = PresenceIdentity::new("user-1", "Ada", "#c2185b");

        assert_eq!(
            ada.as_user(),
            json!({ "id": "user-1", "name": "Ada", "color": "#c2185b" })
        );
        assert_eq!(
            (ada.id(), ada.name(), ada.colour()),
            ("user-1", "Ada", "#c2185b")
        );
    }
}
