//! Whatever the writers do, all of them and the server end with the same document, and
//! nobody's words are lost: `DocumentClient`s on a real hub over the memory transport, with
//! messages delivered in order and then late, twice and out of order.
//!
//! Every run draws its chances from a seed it prints. `YRS_SEED=<seed>` runs a test with
//! that seed alone.

#![cfg(feature = "client")]

mod client_desk;
mod support;

use client_desk::Desk;
use fundamental_yrs::hub::{CompactionPolicy, DocumentAccess};
use std::collections::hash_map::RandomState;
use std::env::var;
use std::hash::{BuildHasher as _, Hasher as _};
use support::{
    Client, CountingStore, Hub, HubBuilder, NamedGate, SeenProjection, document,
    empty_state_vector, gated_hub, rendered, text_of,
};
use yrs::types::Attrs;
use yrs::updates::decoder::Decode as _;
use yrs::{Any, GetString as _, StateVector, Text as _, TextRef, TransactionMut};

const WRITERS: [(&str, u64); 3] = [("ada", 1), ("grace", 2), ("lin", 3)];
const PARAGRAPHS: &str = "The first paragraph.\nThe second paragraph.\nThe third paragraph.\n";

/// The seeds a test runs with: the one in `YRS_SEED`, or a few new ones.
fn seeds() -> Vec<u64> {
    if let Ok(seed) = var("YRS_SEED") {
        return vec![seed.parse().expect("YRS_SEED is a number")];
    }
    let first = RandomState::new().build_hasher().finish();
    (0..8).map(|run| first.wrapping_add(run)).collect()
}

/// Chance from a seed (SplitMix64), so that a run can be had again.
struct Dice(u64);

impl Dice {
    /// A number below `sides`.
    fn roll(&mut self, sides: u32) -> u32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        u32::try_from((mixed ^ (mixed >> 31)) % u64::from(sides)).expect("below a u32")
    }

    /// Up to `most` letters, at least one.
    fn words(&mut self, most: u32) -> String {
        let letters = b"abcdefghijklmnopqrstuvwxyz ";
        (0..=self.roll(most))
            .map(|_| char::from(letters[self.roll(27) as usize]))
            .collect()
    }
}

/// How the messages between the writers and the hub travel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Delivery {
    /// Each connection hands over its messages in the order they were sent, each once.
    InOrder,
    /// What the hub pushed waits, arrives in any order and some of it twice, and a
    /// connection is lost now and then with what was on its way, so that the client sends
    /// its update again.
    Unruly,
}

/// The writers of document 7 at their desks, and the hub they are on.
struct Room {
    seed: u64,
    dice: Dice,
    delivery: Delivery,
    hub: Hub,
    store: CountingStore,
    gate: NamedGate,
    projection: SeenProjection,
    desks: Vec<Desk>,
}

impl Room {
    /// The first `writers` of ada, grace and lin with the document open on a hub with
    /// `bounds`, which holds the three paragraphs.
    async fn new(
        seed: u64,
        delivery: Delivery,
        writers: usize,
        bounds: impl FnOnce(HubBuilder) -> HubBuilder,
    ) -> Self {
        println!("seed {seed}: YRS_SEED={seed} runs it again");
        let projection = SeenProjection::default();
        let (hub, store, gate) = gated_hub(|hub| bounds(hub.projection(projection.clone())));
        let mut desks = Vec::new();
        for (name, writer) in &WRITERS[..writers] {
            desks.push(Desk::opened(&hub, name, *writer, document(7)).await);
        }
        let mut room = Self {
            seed,
            dice: Dice(seed),
            delivery,
            hub,
            store,
            gate,
            projection,
            desks,
        };
        room.edits(0, |text, txn| text.insert(txn, 0, PARAGRAPHS));
        room.settle().await;
        room
    }

    /// The writer at `at` changes the text their editor shows.
    fn edits(&mut self, at: usize, edit: impl FnOnce(&TextRef, &mut TransactionMut<'_>)) {
        self.desks[at].follows();
        self.desks[at].edits(edit);
    }

    /// The writer at `at` types `words` right after `anchor`.
    fn types_after(&mut self, at: usize, anchor: &str, words: &str) {
        self.edits(at, |text, txn| {
            let shown = text.get_string(&*txn);
            let index = shown.find(anchor).expect("the anchor is shown") + anchor.len();
            text.insert(txn, index as u32, words);
        });
    }

    /// The writer at `at` deletes `words`.
    fn deletes(&mut self, at: usize, words: &str) {
        self.edits(at, |text, txn| {
            let shown = text.get_string(&*txn);
            let index = shown.find(words).expect("the words are shown");
            text.remove_range(txn, index as u32, words.len() as u32);
        });
    }

    /// A writer chosen by chance inserts, deletes, formats or moves a few letters.
    fn scribbles(&mut self) {
        let Self { dice, desks, .. } = self;
        let at = dice.roll(desks.len() as u32) as usize;
        desks[at].follows();
        desks[at].edits(|text, txn| scribble(dice, text, txn));
    }

    /// Hands the writer at `at` a waiting message: the oldest, or under unruly delivery any
    /// of them, and some a second time.
    fn hands_over(&mut self, at: usize) {
        let waiting = self.desks[at].waiting() as u32;
        if waiting == 0 {
            return;
        }
        let (which, again) = match self.delivery {
            Delivery::InOrder => (0, false),
            Delivery::Unruly => (self.dice.roll(waiting) as usize, self.dice.roll(3) == 0),
        };
        self.desks[at].receive_at(which, again);
    }

    /// Moves `steps` messages, each of a writer chosen by chance: to the hub, or to the
    /// writer as the delivery has it. Under unruly delivery a connection is lost at times.
    async fn stirs(&mut self, steps: usize) {
        let sides = if self.delivery == Delivery::Unruly {
            7
        } else {
            6
        };
        for _ in 0..steps {
            let at = self.dice.roll(self.desks.len() as u32) as usize;
            match self.dice.roll(sides) {
                0..=2 => drop(self.desks[at].send_one(&self.hub).await),
                3..=5 => self.hands_over(at),
                _ if self.desks[at].is_online() => {
                    self.desks[at].lose(&self.hub).await;
                    self.desks[at].connect();
                }
                _ => {}
            }
            // Off the connections, whose queues are short.
            for desk in &mut self.desks {
                desk.waiting();
            }
        }
    }

    /// Delivers every message, the last ones in order, until the writers and the hub are
    /// quiet, and lets every editor follow its client.
    async fn settle(&mut self) {
        self.stirs(40).await;
        loop {
            let mut moved = false;
            for desk in &mut self.desks {
                moved |= desk.send(&self.hub).await;
                moved |= desk.receive();
            }
            if !moved {
                break;
            }
        }
        for desk in &mut self.desks {
            desk.follows();
        }
    }

    /// What someone who opens the document now is handed, as a snapshot.
    async fn on_the_hub(&self) -> Vec<u8> {
        let mut reader = Client::new(Some("reader"), 99);
        reader.open(&self.hub, document(7)).await;
        reader.close(&self.hub, document(7)).await;
        reader.since(&empty_state_vector())
    }

    /// Checks that the writers' copies and the hub's are equal, in what they show and in
    /// what they hold of every writer, and that each editor shows its client's document;
    /// answers what they show.
    async fn agreed(&mut self) -> String {
        self.settle().await;
        let seed = self.seed;
        let hub = self.on_the_hub().await;
        let mut copies = vec![(rendered(&hub), state_vector_of(&hub))];
        for desk in &self.desks {
            let copy = desk.client.document().snapshot();
            assert_eq!(rendered(&desk.shows()), rendered(&copy), "seed {seed}");
            copies.push((rendered(&copy), state_vector_of(&copy)));
        }
        let (first, others) = copies.split_first().expect("the hub's copy");
        for other in others {
            assert_eq!(other, first, "seed {seed}");
        }
        first.0.clone()
    }
}

/// Inserts, deletes, formats or moves a few letters of `text`, as the dice fall. A move is
/// what an editor does for one: the letters are cut and put in again elsewhere.
fn scribble(dice: &mut Dice, text: &TextRef, txn: &mut TransactionMut<'_>) {
    let len = text.len(&*txn);
    let kind = if len == 0 { 0 } else { dice.roll(5) };
    let from = dice.roll(len.max(1));
    let count = 1 + dice.roll((len - from).clamp(1, 6));
    let bold = if dice.roll(2) == 0 {
        Any::Null
    } else {
        Any::Bool(true)
    };
    match kind {
        0 | 1 => text.insert(txn, dice.roll(len + 1), &dice.words(5)),
        2 => text.remove_range(txn, from, count),
        3 => text.format(txn, from, count, Attrs::from([("bold".into(), bold)])),
        _ => {
            let shown = text.get_string(&*txn);
            let cut = &shown[from as usize..(from + count) as usize];
            text.remove_range(txn, from, count);
            text.insert(txn, dice.roll(len - count + 1), cut);
        }
    }
}

/// What a snapshot holds of every writer.
fn state_vector_of(snapshot: &[u8]) -> StateVector {
    let copy = Client::new(None, 98);
    copy.apply(snapshot);
    StateVector::decode_v1(&copy.state_vector()).expect("a state vector")
}

/// Ada and grace type three words each after the same word of the first paragraph, neither
/// waiting for the other; answers what all of them show in the end.
async fn two_type_at_once(seed: u64, delivery: Delivery) -> String {
    let mut room = Room::new(seed, delivery, 2, |hub| hub).await;
    let typed = [
        [("The first", " ada"), (" ada", " was"), (" was", " here")],
        [
            ("The first", " grace"),
            (" grace", " came"),
            (" came", " too"),
        ],
    ];
    for word in 0..3 {
        for (at, words) in typed.iter().enumerate() {
            room.types_after(at, words[word].0, words[word].1);
        }
        room.stirs(3).await;
    }
    room.agreed().await
}

/// Ada, grace and lin scribble 80 times while their messages move; the room is not settled.
async fn three_scribble(
    seed: u64,
    delivery: Delivery,
    bounds: impl FnOnce(HubBuilder) -> HubBuilder,
) -> Room {
    let mut room = Room::new(seed, delivery, 3, bounds).await;
    for _ in 0..80 {
        room.scribbles();
        room.stirs(2).await;
    }
    room
}

/// Ada types in the second paragraph while she is offline; meanwhile grace and lin type in
/// the first and the third and grace deletes the second. Answers what all show once ada is
/// back.
async fn one_returns(seed: u64, delivery: Delivery) -> String {
    let mut room = Room::new(seed, delivery, 3, |hub| hub).await;
    room.desks[0].lose(&room.hub).await;
    room.types_after(0, "The second", " ada");
    room.types_after(1, "The first", " grace was here");
    room.stirs(4).await;
    room.types_after(0, " ada", " wrote");
    room.types_after(2, "The third", " lin too");
    room.stirs(4).await;
    room.types_after(0, " wrote", " this");
    room.deletes(1, "The second paragraph.\n");
    room.settle().await;
    room.desks[0].connect();
    room.agreed().await
}

fn assert_both_in_one_piece(seed: u64, shown: &str) {
    assert!(
        shown.contains(" ada was here") && shown.contains(" grace came too"),
        "seed {seed}: {shown}"
    );
}

fn assert_the_others_words_are_kept(seed: u64, shown: &str) {
    let kept = [
        "The first grace was here",
        "The third lin too",
        " ada wrote this",
    ];
    assert!(
        kept.iter().all(|words| shown.contains(words)) && !shown.contains("second paragraph"),
        "seed {seed}: {shown}"
    );
}

#[tokio::test]
async fn two_writers_typing_in_one_paragraph_at_once_both_keep_their_words_in_one_piece() {
    for seed in seeds() {
        let shown = two_type_at_once(seed, Delivery::InOrder).await;

        assert_both_in_one_piece(seed, &shown);
    }
}

#[tokio::test]
async fn three_writers_editing_at_random_end_with_four_equal_copies() {
    for seed in seeds() {
        let mut room = three_scribble(seed, Delivery::InOrder, |hub| hub).await;

        // `agreed` holds the four copies against each other.
        room.agreed().await;
    }
}

#[tokio::test]
async fn a_writer_back_from_offline_ends_equal_to_the_others_and_their_words_are_kept() {
    for seed in seeds() {
        let shown = one_returns(seed, Delivery::InOrder).await;

        assert_the_others_words_are_kept(seed, &shown);
    }
}

#[tokio::test]
async fn late_double_and_reordered_messages_keep_two_writers_words_in_one_piece() {
    for seed in seeds() {
        let shown = two_type_at_once(seed, Delivery::Unruly).await;

        assert_both_in_one_piece(seed, &shown);
    }
}

#[tokio::test]
async fn late_double_and_reordered_messages_leave_three_random_writers_equal() {
    for seed in seeds() {
        let mut room = three_scribble(seed, Delivery::Unruly, |hub| hub).await;

        room.agreed().await;
    }
}

#[tokio::test]
async fn late_double_and_reordered_messages_keep_the_words_typed_while_one_was_offline() {
    for seed in seeds() {
        let shown = one_returns(seed, Delivery::Unruly).await;

        assert_the_others_words_are_kept(seed, &shown);
    }
}

#[tokio::test]
async fn a_writer_whose_update_is_refused_ends_equal_to_the_others_without_that_change() {
    for seed in seeds() {
        let mut room = Room::new(seed, Delivery::InOrder, 3, |hub| hub).await;
        room.types_after(0, "The first", " ada one");
        room.types_after(2, "The third", " lin one");
        room.settle().await;

        room.gate.set("lin", DocumentAccess::Read);
        room.types_after(2, " lin one", " lin refused");
        room.types_after(1, "The second", " grace one");
        room.settle().await;
        room.gate.unset("lin");
        room.types_after(2, " lin one", " lin two");
        room.types_after(0, " ada one", " ada two");

        let shown = room.agreed().await;
        let kept = [
            "The first ada one ada two",
            "The second grace one",
            " lin one lin two",
        ];
        assert!(
            kept.iter().all(|words| shown.contains(words)) && !shown.contains("refused"),
            "seed {seed}: {shown}"
        );
    }
}

#[tokio::test]
async fn editors_with_default_options_that_hand_over_every_update_end_equal_to_their_clients() {
    for seed in seeds() {
        let mut room = Room::new(seed, Delivery::InOrder, 2, |hub| hub).await;
        for desk in &mut room.desks {
            desk.tidies();
        }
        // Both make letters bold and plain again among their other edits.
        for _ in 0..80 {
            room.scribbles();
            room.stirs(2).await;
        }

        // `agreed` holds what each editor shows against its client's document.
        room.agreed().await;
    }
}

#[tokio::test]
async fn compaction_in_the_middle_of_a_run_changes_no_outcome() {
    for seed in seeds() {
        let mut plain = three_scribble(seed, Delivery::Unruly, |hub| hub).await;
        let plain = plain.agreed().await;

        let often = CompactionPolicy::default().max_updates(2);
        let mut room = three_scribble(seed, Delivery::Unruly, |hub| hub.compaction(often)).await;

        let compacted = room.store.stored(document(7)).await.snapshot_sequence();
        assert!(compacted > 0, "seed {seed}: the log was not compacted");
        assert_eq!(room.agreed().await, plain, "seed {seed}");
    }
}

#[tokio::test]
async fn the_projections_last_state_and_a_fresh_load_equal_the_document() {
    for seed in seeds() {
        let mut room = three_scribble(seed, Delivery::Unruly, |hub| hub).await;
        let shown = room.agreed().await;

        let hub = room.on_the_hub().await;
        let projected = room.projection.seen().pop().expect("a projection").text;
        let stored = room.store.stored(document(7)).await.open(document(7));
        let loaded = stored.expect("the stored document opens").snapshot();
        assert_eq!(projected, text_of(&hub), "seed {seed}");
        assert_eq!(
            (rendered(&loaded), state_vector_of(&loaded)),
            (shown, state_vector_of(&hub)),
            "seed {seed}"
        );
    }
}
