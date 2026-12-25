//! A model is stored in, and read back from, TypeDB's engine run inside this process.
//!
//! The cases are the ones every backend owes a repository, the same list the pinned container
//! runs in `an_entity_is_stored_in_typedb`; this binary runs them with no server, each on a
//! memory database of its own.

mod support;

use fundamental_typeql::TypeqlPool;
use fundamental_typeql_memory::MemoryTypedb;
use tracing_test::traced_test;

/// Runs `case` on an empty memory database of its own, gone when the case ends.
async fn in_memory<C: AsyncFnOnce(TypeqlPool)>(case: C) {
    let database = MemoryTypedb::new().expect("a memory database");
    case(database.pool()).await;
}

support::entity_cases!(in_memory);

#[traced_test]
#[tokio::test(flavor = "multi_thread")]
async fn a_read_of_a_pool_logs_no_warning_and_no_refusal() {
    in_memory(support::every_read_of_a_pool_ends_without_a_refusal).await;

    logs_assert(support::no_read_was_refused);
}

/// The cases of a relation repository, in a module of their own beside the entity's.
mod a_relation_is_stored_in_memory {
    use super::in_memory;

    crate::support::relations::relation_cases!(in_memory);
}

/// The cases of models that inherit, in a module of their own.
mod a_hierarchy_is_stored_in_memory {
    use super::in_memory;

    crate::support::inheritance::inheritance_cases!(in_memory);
}

/// The cases of hand-written TypeQL: `typeql!` queries, typed answers and functions.
mod a_query_is_written_by_hand_in_memory {
    use super::in_memory;

    crate::support::raw::raw_cases!(in_memory);
}

/// The cases of models that are deleted by marking them, in a module of their own.
mod a_model_is_soft_deleted_in_memory {
    use super::in_memory;

    crate::support::soft_delete::soft_delete_cases!(in_memory);
}

/// The cases of models with encrypted fields, in a module of their own.
mod a_secret_is_stored_encrypted_in_memory {
    use super::in_memory;

    crate::support::encryption::encryption_cases!(in_memory);
}

/// The cases of resealing encrypted fields under the current keys, in a module of their own.
mod a_secret_is_resealed_in_memory {
    use super::in_memory;

    crate::support::reseal::reseal_cases!(in_memory);
}

/// The cases of a field converted between plain text and ciphertext where it is stored.
mod a_field_is_converted_in_place_in_memory {
    use super::in_memory;

    crate::support::in_place::in_place_cases!(in_memory);
}

/// The cases of the limits a transaction is opened with, in a module of their own.
mod a_transaction_is_limited_in_memory {
    use super::in_memory;

    crate::support::timeouts::timeout_cases!(in_memory);
}
