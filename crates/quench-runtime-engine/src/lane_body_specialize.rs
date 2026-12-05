//! A lane body's specialization at its function's entries and loops (`specialize_lane_body`):
//! the attempt a view makes at its body, and the state each attempt leaves (`body_after`).

use super::super::Handler;
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::vm::tier_policy::RECURRENT_ENTRIES;

/// A specialization attempt's outcome, with the entries, recompiles and leaves the body carries on with.
type BodyAttempt = (crate::compiled::LaneBodyOutcome, u32, u8, LaneLeaves);

/// Whether the mode compiles function bodies at all (Cranelift's tiers or `--b-jit`'s stencils): `--no-jit` compiles none.
fn mode_compiles_bodies() -> bool {
    crate::compiled::admission::specialize(crate::compiled::admission::UnitRequest {
        kind: crate::compiled::admission::UnitKind::Body,
        facts: Default::default(),
    })
    .compiled()
    .is_some()
}

#[quench_macros::ext(LaneViewSpecializeOps)]
impl LaneView {
    /// A mode with neither Cranelift function tiers nor `--b-jit`'s stencil bodies compiles no
    /// function body: the view's body is declined, once.
    fn declined_by_mode(&self) -> bool {
        let declined = !mode_compiles_bodies();
        if declined {
            // SAFETY: as `lane_body`.
            unsafe { *self.tier().tier_lane.get() = LaneBody::Declined };
        }
        declined
    }

    /// Counts an entry of a warming body between its attempts in place (not its first, which weighs the mode's decline):
    /// whether it did. The full path cost a warming or unpaid recursive callee ~50 Ir a call (the mode's decline, the
    /// image lookup, the body's move out and back; k02_fib under --u-jit).
    /// The count to weigh at is found once per stretch between attempts (`weigh_at`), not per entry.
    pub(crate) fn counted_between_attempts(&self, looped: bool) -> bool {
        // SAFETY: as `lane_body`.
        let LaneBody::Unspecialized { entries, .. } =
            (unsafe { &mut *self.tier().tier_lane.get() })
        else {
            return false;
        };
        if *entries == 0 || looped {
            return false;
        }
        let next = entries.saturating_add(1);
        let epoch = self.body_epoch();
        let (found_epoch, from, at) = self.tier().weigh_at.get();
        if found_epoch == epoch && from <= *entries && next < at {
            *entries = next;
            return true;
        }
        if self.attempts_at(next) || self.recurrent(next) {
            return false;
        }
        *entries = next;
        self.tier()
            .weigh_at
            .set((epoch, next, self.next_weighed(next)));
        true
    }

    /// The first entry count past `entries` at which a warming body weighs its compile: its next attempt
    /// (`attempts_at`), or, where it may still recur, the next `RECURRENT_ENTRIES` multiple (`recurrent`).
    fn next_weighed(&self, entries: u32) -> u32 {
        let mut attempt = self.warmup_entries();
        while attempt <= entries {
            attempt = attempt.saturating_add(attempt);
            if attempt == u32::MAX {
                break;
            }
        }
        let history = self.tier().history.get();
        let recurs = history.lifetimes == 0 && !history.unpaid;
        if recurs {
            attempt.min((entries - entries % RECURRENT_ENTRIES).saturating_add(RECURRENT_ENTRIES))
        } else {
            attempt
        }
    }

    /// The body epoch: how many specialization attempts the view has made (`specialize_lane_body`).
    pub(crate) fn body_epoch(&self) -> u32 {
        self.tier().body_epoch.get()
    }

    /// Counts an entry toward the frameless body and specializes it at the warm-up; whether
    /// the body is still warming or specialized, so its prologue stays. A specialized body is
    /// a fact of the view from then on: its prologue record enters it with `entry`, which
    /// tests nothing the specialization proved (`lane_body_entry`).
    pub(crate) fn specialize_lane_body(
        &self,
        entry: Handler,
        looped: bool,
        work: impl FnOnce(crate::compiled::LaneBodyWork) -> crate::compiled::LaneBodyOutcome,
    ) -> bool {
        if self.counted_between_attempts(looped) {
            return true;
        }
        if self.declined_by_mode() {
            return false;
        }
        self.settle_retired_body();
        // SAFETY: as `lane_body`; specializing runs no lane body, and the body is out of the view while the VM works on it.
        let body = unsafe { &mut *self.tier().tier_lane.get() };
        if awaits_look(body) {
            return true;
        }
        let (outcome, entries, recompiles, stuck) = match self.take_body_attempt(body, looped, work)
        {
            Ok(attempt) => attempt,
            Err(answer) => return answer,
        };
        *body = self.body_after(
            outcome,
            quench_runtime::vm::tier_policy::body_tier_in_lane(),
            entry,
            entries,
            recompiles,
            stuck,
        );
        // A state change moves the epoch; a body still warming (its entries counted) does not, so a refused loop backs off.
        if !matches!(body, LaneBody::Unspecialized { .. }) {
            self.bump_body_epoch();
        }
        !matches!(body, LaneBody::Declined)
    }

    /// Takes the body out of the view for one specialization attempt: `Ok` with the attempt's
    /// outcome and the state it carries over, or `Err` with the answer the view gives where
    /// no compile work runs. A body that stays as it was is put back.
    fn take_body_attempt(
        &self,
        body: &mut LaneBody,
        looped: bool,
        work: impl FnOnce(crate::compiled::LaneBodyWork) -> crate::compiled::LaneBodyOutcome,
    ) -> Result<BodyAttempt, bool> {
        match std::mem::replace(body, LaneBody::Declined) {
            LaneBody::Unspecialized {
                entries,
                recompiles,
                stuck,
            } if self.attempt_due(looped, entries) => {
                self.compile_attempt(body, entries, recompiles, stuck, work)
            }
            LaneBody::Unspecialized {
                entries,
                recompiles,
                stuck,
            } => {
                self.warm_entry(body, entries, recompiles, stuck);
                Err(true)
            }
            LaneBody::Compiling {
                pending,
                recompiles,
                stuck,
                ..
            } => Ok((
                work(crate::compiled::LaneBodyWork::Poll(pending)),
                0,
                recompiles,
                stuck,
            )),
            settled => {
                *body = settled;
                Err(!matches!(body, LaneBody::Declined))
            }
        }
    }

    /// Counts an entry of a body still warming: its first entry starts the warm-up clock.
    fn warm_entry(&self, body: &mut LaneBody, entries: u32, recompiles: u8, stuck: LaneLeaves) {
        let ticks = warm_ticks();
        if entries == 0 {
            self.tier().warm_since.set(ticks);
        }
        *body = LaneBody::Unspecialized {
            entries: entries.saturating_add(1),
            recompiles,
            stuck,
        };
    }

    /// Whether an unspecialized body with `entries` is due its attempt: a looping caller asks
    /// at once, and otherwise at the entry counts the view weighs (`attempts_at`, `recurrent`).
    fn attempt_due(&self, looped: bool, entries: u32) -> bool {
        looped
            || self.attempts_at(entries.saturating_add(1))
            || self.recurrent(entries.saturating_add(1))
    }

    /// The compile attempt of a body that is due one: its work's outcome, or `Err(false)` with
    /// the body kept as it was when the mode cannot afford a compile now.
    fn compile_attempt(
        &self,
        body: &mut LaneBody,
        entries: u32,
        recompiles: u8,
        stuck: LaneLeaves,
        work: impl FnOnce(crate::compiled::LaneBodyWork) -> crate::compiled::LaneBodyOutcome,
    ) -> Result<BodyAttempt, bool> {
        if !self.affords_compile() {
            *body = LaneBody::Unspecialized {
                entries,
                recompiles,
                stuck,
            };
            return Err(false);
        }
        crate::compiled::base_region::count(crate::compiled::base_region::Event::BodyCompile);
        if !self.attempts_at(entries.saturating_add(1)) {
            crate::compiled::base_region::count(crate::compiled::base_region::Event::BodyRecurrent);
        }
        // A predecessor's few leaves are the specialization's feedback (`stuck`). Every attempt is priced on its entries
        // and loop work, a recurrent or looping one too: unpriced, setup functions compiled 8k-30k IR for nothing (TOD-2194).
        let generic: Vec<_> = stuck.exits().collect();
        let outcome = work(crate::compiled::LaneBodyWork::Start {
            generic: &generic,
            shrinks: self.tier().history.get().shrinks,
            observed: Some(entries.saturating_add(1)),
            looped: None,
            called: self.called_by_bodies(),
            caller: self,
        });
        Ok((outcome, entries, recompiles, stuck))
    }

    /// Moves the body epoch on: a state change that the view's attempts depend on.
    fn bump_body_epoch(&self) {
        let epochs = &self.tier().body_epoch;
        epochs.set(epochs.get().wrapping_add(1));
    }

    /// The body of a function of a program with a loaded AOT image: `install` takes it from the
    /// image (`Vm::install_ahead_body`) at once, with no warm-up, no compile budget and no tier
    /// gate, since an image has no profiling phase. It is the ladder's first body: its leaves
    /// respecialize it on the JIT's route (`specialize_in_lane`). Whether it has a body.
    /// It is priced as a quick body of `quick_ir` IR instructions: once its runs repay the optimizing compile, the
    /// JIT respecializes it on what the run observed, its call targets above all (`LaneView::optimize_due`).
    // HAND-WRITTEN [branches per tier]
    // Why: decides by hand when the ahead lane body is installed, settling the retired body before the install callback runs.
    // Delete by: route the install choice through the tier model pick, so the tier comes from the model rather than this method's branch.
    pub(crate) fn install_ahead_lane_body(
        &self,
        entry: Handler,
        quick_ir: usize,
        install: impl FnOnce() -> Option<
            std::rc::Rc<quench_runtime::vm::engine_types::PublishedLaneMethod>,
        >,
    ) -> bool {
        self.settle_retired_body();
        // SAFETY: as `lane_body`; installing runs no lane body, and the body is out of the view while the VM works on it.
        let body = unsafe { &mut *self.tier().tier_lane.get() };
        match std::mem::replace(body, LaneBody::Declined) {
            LaneBody::Unspecialized {
                recompiles, stuck, ..
            } => self.installed_ahead_body(body, install, entry, quick_ir, recompiles, stuck),
            settled => *body = settled,
        }
        !matches!(body, LaneBody::Declined)
    }

    /// The state an unspecialized view takes from its image's body, once `install` has run.
    /// Priced as a quick body only where the mode can compile the optimizing one: under `--no-jit` an image
    /// body is the last body, and a due respecialization would only retire it to the interpreter.
    fn installed_ahead_body(
        &self,
        body: &mut LaneBody,
        install: impl FnOnce() -> Option<
            std::rc::Rc<quench_runtime::vm::engine_types::PublishedLaneMethod>,
        >,
        entry: Handler,
        quick_ir: usize,
        recompiles: u8,
        stuck: LaneLeaves,
    ) {
        let outcome = install().map_or(
            crate::compiled::LaneBodyOutcome::Declined,
            crate::compiled::LaneBodyOutcome::Published,
        );
        let published = matches!(outcome, crate::compiled::LaneBodyOutcome::Published(_));
        *body = self.body_after(
            outcome,
            quench_runtime::jit_mode::Tier::Ahead,
            entry,
            0,
            recompiles,
            stuck,
        );
        if published && mode_compiles_bodies() {
            self.note_compile_level(true, quick_ir);
        }
        self.bump_body_epoch();
    }

    /// The body a view's compile work came to (`LaneBodyOutcome`) makes of it; a compile in
    /// flight records the inlining its plan fits (`LaneBodyHistory::shrinks`).
    fn body_after(
        &self,
        outcome: crate::compiled::LaneBodyOutcome,
        tier: quench_runtime::jit_mode::Tier,
        entry: Handler,
        entries: u32,
        recompiles: u8,
        stuck: LaneLeaves,
    ) -> LaneBody {
        count_body_outcome(&outcome);
        match outcome {
            crate::compiled::LaneBodyOutcome::Published(published) => {
                self.respecialize_callers();
                self.specialized(entry, published, tier, recompiles, stuck)
            }
            // A deferred body waits for its callees' bodies; a b-jit body serves a base one better
            // (the entry stitches that body, `Vm::base_body_work`), and the u-jit body waits.
            crate::compiled::LaneBodyOutcome::Deferred | crate::compiled::LaneBodyOutcome::Base => {
                LaneBody::Unspecialized {
                    entries: entries.saturating_add(1),
                    recompiles,
                    stuck,
                }
            }
            crate::compiled::LaneBodyOutcome::Short => {
                self.tier().history.set(LaneBodyHistory {
                    short: true,
                    ..self.tier().history.get()
                });
                LaneBody::Declined
            }
            crate::compiled::LaneBodyOutcome::Declined => self.declined_compile(),
        }
    }

    /// A compile the view declined: counted as dropped bodies when it had lifetimes, and its
    /// decline reason taken into the view's stats.
    fn declined_compile(&self) -> LaneBody {
        if self.tier().history.get().lifetimes > 0 {
            crate::dispatch_fast::lane_body_stats::decline("dropped bodies");
        }
        self.tier()
            .body_stats
            .declined
            .set(crate::dispatch_fast::lane_body_stats::take_decline());
        LaneBody::Declined
    }

    /// `specialize_lane_body` at once, past the warm-up: a hot loop's backward jump has run
    /// its calls, so their sites have linked (`lane_loop_retire`).
    pub(crate) fn specialize_lane_body_now(
        &self,
        entry: Handler,
        looped: bool,
        specialize: impl FnOnce(crate::compiled::LaneBodyWork) -> crate::compiled::LaneBodyOutcome,
    ) {
        self.skip_warm_up();
        self.specialize_lane_body(entry, looped, specialize);
        // Its entries are few (the loop is what is hot): the next one compiles where this one
        // waited for its callees' bodies (`LaneBodyOutcome::Deferred`).
        self.skip_warm_up();
    }

    /// Whether the tier model priced a compile of its body and found it would not pay
    /// (`LaneBodyOutcome::Unpaid`): its entries alone decide when it looks again.
    pub(crate) fn body_unpaid(&self) -> bool {
        self.tier().history.get().unpaid
    }

    /// A function whose bodies lifecycle edges discarded warms as any entry does.
    fn skip_warm_up(&self) {
        // SAFETY: as `lane_body`; no lane body runs here.
        if let LaneBody::Unspecialized { entries, .. } =
            unsafe { &mut *self.tier().tier_lane.get() }
            && self.tier().history.get().lifetimes == 0
            && !self.tier().history.get().unpaid
        {
            *entries = u32::from(self.tiers.lane_body.warmup()) - 1;
        }
    }
}

/// Counts the outcome of a lane body's compile work (`base_region::count`).
fn count_body_outcome(outcome: &crate::compiled::LaneBodyOutcome) {
    use crate::compiled::{
        LaneBodyOutcome as O,
        base_region::{Event, count},
    };
    count(match outcome {
        O::Published(_) => Event::BodyPublished,
        O::Short => Event::BodyShort,
        O::Declined => Event::BodyDeclined,
        O::Deferred => Event::BodyDeferred,
        O::Base => Event::BodyBase,
    });
}
