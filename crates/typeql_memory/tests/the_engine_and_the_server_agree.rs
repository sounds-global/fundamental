//! The engine in this process and the pinned server give one answer to everything the
//! framework sends.
//!
//! Sequences of repository writes, reads, typed queries and racing transactions are generated
//! from a fixed seed and run on a [`MemoryTypedb`] and on a database of the pinned container.
//! After every step both must have answered the same: the same value, or the same error with
//! the same codes in the same order. A fixed script does the same below the repositories, on
//! the rules a server's transaction service adds around the engine.
//!
//! Needs Docker, so it is left out of the default run.

mod differential;
mod scripts;

use differential::{Op, ops, play};
use fundamental_test_containers::typeql::{TypedbServer, TypeqlDatabase};
use fundamental_typeql_memory::MemoryTypedb;
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::TestRunner;
use scripts::script::{Step, play_script, scripts};

/// How many sequences are generated, and how long each is.
const SEQUENCES: usize = 32;
const OPS: usize = 24;

async fn database() -> TypeqlDatabase {
    let server = TypedbServer::shared().await.expect("a TypeDB server");
    TypeqlDatabase::mint(server).await.expect("a test database")
}

/// The sequences of this run: the same ones every run, since the seed is fixed.
fn sequences() -> Vec<Vec<Op>> {
    let mut runner = TestRunner::deterministic();
    let sequence = ops(OPS);
    (0..SEQUENCES)
        .map(|_| {
            sequence
                .new_tree(&mut runner)
                .expect("a sequence")
                .current()
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn generated_sequences_are_answered_alike() {
    for (index, sequence) in sequences().into_iter().enumerate() {
        let memory = MemoryTypedb::new().expect("a memory database").pool();
        let server = database().await;
        let in_memory = play(&memory, &sequence).await;
        let on_server = play(server.pool(), &sequence).await;

        for (step, (ours, theirs)) in in_memory.iter().zip(&on_server).enumerate() {
            assert_eq!(
                ours,
                theirs,
                "sequence {index}, step {step}: memory (left) and the server (right) differ \
                 after\n{:#?}",
                &sequence[..step.min(sequence.len())]
            );
        }
        assert_eq!(in_memory.len(), on_server.len(), "sequence {index}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_rules_of_a_transaction_are_the_servers() {
    for (name, script) in scripts() {
        let memory = MemoryTypedb::new().expect("a memory database").pool();
        let server = database().await;
        let in_memory = play_script(&memory, &script).await;
        let on_server = play_script(server.pool(), &script).await;

        let steps: Vec<&Step> = script.iter().collect();
        assert_eq!(
            in_memory, on_server,
            "script `{name}`: memory (left) and the server (right) differ over\n{steps:#?}"
        );
    }
}
