//! What the driver's backend owes operations, on the pinned container: a connection rotated
//! onto another credential. The limits one transaction is opened with are every backend's to
//! honour, and are in `support::timeouts`.

mod rotation;
