//! [`DocumentActor`]: who made a change to a document.

/// Who made the change a [`DocumentProjection`](crate::hub::DocumentProjection) is shown. A
/// hub takes it from the connection the update came on, never from the update or its message.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocumentActor<'a, P> {
    /// The principal of the connection that sent the update.
    Principal(&'a P),
}
