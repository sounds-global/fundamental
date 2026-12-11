//! The policy of the pages under `/teams/{team}`: the team in the address is public, readable by
//! anyone, as every page of the fixture is.

use fundamental::web::PagePolicy;

/// Declares the captured `team` public.
pub fn policy() -> PagePolicy {
    PagePolicy::new().public_param("team")
}
