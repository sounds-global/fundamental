//! The policy of the pages under `/teams/{team}`: the team in the address is public, readable by
//! anyone, as every page of the fixture is.


/// Declares the captured `team` public.
//! The team pages: the team a page shows is named by its address, and anyone may read it.

use fundamental::web::PagePolicy;

/// The `team` segment is public: every team's page is open to every reader.
pub fn policy() -> PagePolicy {
    PagePolicy::new().public_param("team")
}
