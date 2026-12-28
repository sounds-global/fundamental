//! [`DocumentActor`]: who made a change to a document.

/// Who made the change a [`DocumentProjection`](crate::hub::DocumentProjection) is shown. A
/// hub takes it from the connection the update came on, never from the update or its message;
/// the app's own code names it when it hands a change to
/// [`DocumentHub::apply`](crate::hub::DocumentHub::apply).
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocumentActor<'a, P> {
    /// The principal of the connection that sent the update.
    Principal(&'a P),
    /// The server itself: the app's own code, or a document that is projected again.
    Server,
}
