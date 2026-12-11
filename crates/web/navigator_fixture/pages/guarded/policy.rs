//! The guarded pages: only a signed-in reader sees them; anyone else gets the gate.

use fundamental::web::PagePolicy;

/// Every page under `/guarded` asks for a signed-in reader.
pub fn policy() -> PagePolicy {
    PagePolicy::new().signed_in()
}
