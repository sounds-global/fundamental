//! [`EvalContext`]: the state shared across one check evaluation.

use std::collections::HashMap;
use std::mem::take;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use tracing::{debug, error, instrument};

use super::check_path::CheckKey;
use super::{EvalLimits, Justification};
use crate::error::AuthzError;
use crate::tuple::{ReadScope, WallTime};

/// Per-request evaluation state: the read scope, the read budget, the instant caveats read
/// as `now`, and the memo of decided sub-questions.
///
/// Shared across concurrent branches, so the budget is atomic and the memo locked; both are
/// path-independent, unlike cycle detection. `now` is read once, so the memo stays sound.
///
/// One context can answer several questions in turn (see
/// [`next_question`](Self::next_question)): the read budget is each question's own, and a
/// sub-question one question decided is shared with the questions after it only when that
/// question met no cycle, since a decision cut short by a cycle belongs to its path. A shared
/// decision keeps the sub-questions its walk asked, so a later question is held to the depth
/// bound as if it had walked them itself.
pub(super) struct EvalContext<'s, K: ReadScope, J: Justification = ()> {
    limits: EvalLimits,
    scope: &'s K,
    reads_used: AtomicUsize,
    now: i64,
    memo: Mutex<HashMap<CheckKey, Walked<J>>>,
    /// The decisions earlier questions share with later ones; each entry here is decided.
    settled: HashMap<CheckKey, Walked<J>>,
    cycle_cut: AtomicBool,
}

/// What the walk knows of one sub-question: the answer once it has one, and the sub-questions
/// its walk asked, each one level deeper, in the order they were answered.
struct Walked<J> {
    decision: Option<Option<J>>,
    asked: Vec<CheckKey>,
}

// Not derived: that would ask `J: Default`.
impl<J> Default for Walked<J> {
    fn default() -> Self {
        Self {
            decision: None,
            asked: Vec::new(),
        }
    }
}

impl<'s, K: ReadScope, J: Justification> EvalContext<'s, K, J> {
    /// Creates a fresh context for one evaluation, reading through `scope`.
    ///
    /// # Errors
    ///
    /// [`AuthzError::ImplausibleClock`] if the scope's `now` is before 2026-01-01.
    pub(super) fn new(limits: EvalLimits, scope: &'s K) -> Result<Self, AuthzError> {
        let now = plausible_now(scope.now())?;
        Ok(Self {
            limits,
            scope,
            reads_used: AtomicUsize::new(0),
            now,
            memo: Mutex::new(HashMap::new()),
            settled: HashMap::new(),
            cycle_cut: AtomicBool::new(false),
        })
    }

    /// Ends the current question and readies the context for the next one, returning the
    /// reads the ended question used.
    ///
    /// The next question gets the whole read budget again. Its walk keeps what the ended
    /// question decided only when that walk met no cycle; otherwise those decisions are
    /// dropped, and the next question decides them again for itself.
    pub(super) fn next_question(&mut self) -> usize {
        let walked = take(self.memo.get_mut().expect("eval memo mutex poisoned"));
        if !take(self.cycle_cut.get_mut()) {
            for (key, walked) in walked.into_iter().filter(|(_, w)| w.decision.is_some()) {
                // One taken from `settled` asked nothing this time: keep what it first asked.
                self.settled.entry(key).or_insert(walked);
            }
        }
        take(self.reads_used.get_mut())
    }

    /// Records that the walk denied a branch because it closed a cycle.
    pub(super) fn mark_cycle_cut(&self) {
        self.cycle_cut.store(true, Ordering::Relaxed);
    }

    pub(super) fn limits(&self) -> &EvalLimits {
        &self.limits
    }

    pub(super) fn scope(&self) -> &'s K {
        self.scope
    }

    /// The instant caveats read as `now`, in whole seconds since the Unix epoch.
    pub(super) fn now(&self) -> i64 {
        self.now
    }

    /// Charges one tuple read against the budget.
    ///
    /// Bounds the total reads across all concurrent branches.
    ///
    /// # Errors
    ///
    /// Returns [`AuthzError::BudgetExceeded`] once the read budget is exhausted.
    pub(super) fn charge_read(&self) -> Result<(), AuthzError> {
        // The read that pushes the count over the limit is rejected, so exactly `max_reads` pass.
        if self.reads_used.fetch_add(1, Ordering::Relaxed) >= self.limits.max_reads {
            return Err(AuthzError::BudgetExceeded {
                budget: self.limits.max_reads,
            });
        }
        Ok(())
    }

    pub(super) fn reads_used(&self) -> usize {
        self.reads_used.load(Ordering::Relaxed)
    }

    /// A memoized decision for `key`, asked at `depth`: `Some(None)` a denial, `Some(Some(j))`
    /// an allow.
    ///
    /// # Errors
    ///
    /// [`AuthzError::DepthExceeded`] if an earlier question decided `key` by a walk that goes
    /// past the depth bound from `depth`.
    #[instrument(level = "debug", skip(self, key), fields(object = ?key.0, relation = ?key.1, subject = ?key.2))]
    pub(super) fn memoized(
        &self,
        key: &CheckKey,
        depth: usize,
    ) -> Result<Option<Option<J>>, AuthzError> {
        let mut memo = self.memo.lock().expect("eval memo mutex poisoned");
        if !is_decided(&memo, key) && self.settled.contains_key(key) {
            self.share(&mut memo, key, depth)?;
        }
        Ok(memo.get(key).and_then(|walked| walked.decision.clone()))
    }

    /// [`replay`](Self::replay)s an earlier question's decision on `key`, logging the outcome.
    fn share(
        &self,
        memo: &mut HashMap<CheckKey, Walked<J>>,
        key: &CheckKey,
        depth: usize,
    ) -> Result<(), AuthzError> {
        debug!(?key, depth, "replaying a decision an earlier question made");
        self.replay(memo, key, depth).inspect_err(|error| {
            debug!(
                ?key,
                depth,
                %error,
                "refused an earlier question's decision: its walk goes past the depth bound"
            );
        })
    }

    /// Takes a settled decision into this question's memo by walking again, without a read,
    /// what its walk asked: each sub-question meets the depth bound where this question would
    /// have met it, and is memoized where this question would have memoized it.
    fn replay(
        &self,
        memo: &mut HashMap<CheckKey, Walked<J>>,
        key: &CheckKey,
        depth: usize,
    ) -> Result<(), AuthzError> {
        if depth > self.limits.max_depth {
            return Err(AuthzError::DepthExceeded {
                depth: self.limits.max_depth,
            });
        }
        if is_decided(memo, key) {
            return Ok(());
        }
        let Some(settled) = self.settled.get(key) else {
            return Ok(());
        };
        memo.entry(key.clone()).or_default().decision = settled.decision.clone();
        for sub in &settled.asked {
            self.replay(memo, sub, depth + 1)?;
        }
        Ok(())
    }

    /// Records that the walk of `parent` asked `key` and had its answer.
    pub(super) fn record_asked(&self, parent: Option<&CheckKey>, key: CheckKey) {
        if let Some(parent) = parent {
            self.memo
                .lock()
                .expect("eval memo mutex poisoned")
                .entry(parent.clone())
                .or_default()
                .asked
                .push(key);
        }
    }

    pub(super) fn memoize(&self, key: CheckKey, decision: Option<J>) {
        self.memo
            .lock()
            .expect("eval memo mutex poisoned")
            .entry(key)
            .or_default()
            .decision = Some(decision);
    }
}

/// Whether `memo` holds an answer for `key`, not only what its walk has asked so far.
fn is_decided<J>(memo: &HashMap<CheckKey, Walked<J>>, key: &CheckKey) -> bool {
    memo.get(key)
        .is_some_and(|walked| walked.decision.is_some())
}

/// The earliest instant an evaluation's `now` may be: 2026-01-01T00:00:00Z.
///
/// The epoch, which an uncommitted transaction stamps its zookie with, would make
/// `now < until` admit forever.
const EARLIEST_PLAUSIBLE_NOW: i64 = 1_767_225_600;

/// `now` in whole seconds since the epoch, once it is plausible.
///
/// # Errors
///
/// [`AuthzError::ImplausibleClock`] if `now` is before 2026-01-01.
pub(super) fn plausible_now(now: WallTime) -> Result<i64, AuthzError> {
    let now = now.unix_seconds();
    if now < EARLIEST_PLAUSIBLE_NOW {
        error!(
            now,
            floor = EARLIEST_PLAUSIBLE_NOW,
            "authorization evaluation refused: its clock is not plausible"
        );
        return Err(AuthzError::ImplausibleClock {
            unix_seconds: now,
            floor: EARLIEST_PLAUSIBLE_NOW,
        });
    }
    Ok(now)
}
