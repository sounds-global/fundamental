#![doc = include_str!("../docs/guide/overview.md")]

#[doc = include_str!("../docs/guide/setup.md")]
pub mod setup {}

#[doc = include_str!("../docs/guide/modelling_the_domain.md")]
#[doc = "```rust"]
#[doc = include_str!("../examples/people_and_companies/domain.rs")]
#[doc = "```"]
#[doc = include_str!("../docs/guide/modelling.md")]
pub mod modelling {}

#[doc = include_str!("../docs/guide/repositories.md")]
pub mod repositories {}

#[doc = include_str!("../docs/guide/queries.md")]
pub mod queries {}

#[doc = include_str!("../docs/guide/hand_written.md")]
pub mod hand_written {}

#[doc = include_str!("../docs/guide/migrations.md")]
pub mod migrations {}

#[doc = include_str!("../docs/guide/operations.md")]
pub mod operations {}

#[doc = include_str!("../docs/guide/testing.md")]
pub mod testing {}

#[doc = include_str!("../docs/guide/errors.md")]
pub mod errors {}

#[doc = include_str!("../docs/guide/coming_from_sql_and_cql.md")]
pub mod coming_from_sql_and_cql {}
