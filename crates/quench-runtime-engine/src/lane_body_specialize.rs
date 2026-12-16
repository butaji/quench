//! A lane body's specialization at its function's entries and loops (`specialize_lane_body`): the warm path that
//! counts an entry, lets the cost layer decide its promotion (`LaneView::promote`), and runs the compile that
//! decision began (`body_after`).

use super::*;
use crate::dispatch_fast::relink_refused_jumps;
use quench_runtime::vm::engine_types::LaneRow;
use quench_runtime::vm::tier_machine;

/// Whether the mode compiles function bodies at all (Cranelift's tiers or `--b-jit`'s stencils): `--no-jit` compiles none.
fn mode_compiles_bodies() -> bool {
    crate::compiled::admission::specialize(crate::compiled::admission::UnitRequest {
        kind: crate::compiled::admission::UnitKind::body(),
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
            self.tier().history.set(LaneBodyHistory {
                declined: true,
                ..self.tier().history.get()
            });
        }
        declined
    }

    /// A leaf form keeps the view from ever claiming a body: the body is declined, once, so it reads as no
    /// longer warming.
    pub(crate) fn decline_leaf_body(&self) {
        if !self.tier().history.get().declined {
            crate::dispatch_fast::lane_body_stats::decline("leaf form");
            self.declined_compile();
        }
    }

    /// The body epoch: how many state changes of the view's body it has made (`specialize_lane_body`).
    pub(crate) fn body_epoch(&self) -> u32 {
        self.tier().body_epoch.get()
    }

    /// Counts an entry toward the frameless body and lets the cost layer decide its promotion after the entries it has
    /// (`LaneView::promote`); a decided compile runs here. Whether the body is still in the lane, so its prologue stays.
    /// A specialized body is a fact of the view from then on: its prologue record enters it with `entry`, which tests
    /// nothing the specialization proved (`lane_body_entry`).
    pub(crate) fn specialize_lane_body(
        &self,
        codes: &mut tier_machine::Codes,
        entry: LaneRow,
        looped: bool,
        work: impl FnOnce() -> crate::compiled::LaneBodyOutcome,
    ) -> bool {
        if self.declined_by_mode() || self.declined_in_lane() {
            return false;
        }
        self.settle_retired_body(codes);
        // A pending promotion already counted its triggering activation in the
        // prologue. A backedge requests a decision without entering the body.
        if !self.compiling() {
            if looped {
                self.promote(quench_rows::cost::Runs::MAX);
            } else {
                self.count_entry();
                self.promote(self.priced_runs());
            }
            if !self.compiling() {
                return true;
            }
        }
        self.run_compile(codes, entry, work)
    }

    /// Counts an entry of a body still warming, and lets the cost layer decide its promotion once the count reaches the
    /// entries that decision waits for (`LaneBody::next_decision_at`): whether the body stays warming, so the entry runs
    /// its first record. A promotion the cost layer decided is left to `specialize_lane_body`, which runs it.
    pub(crate) fn counted_warming_entry(&self) -> bool {
        if !self.awaiting_body() {
            return false;
        }
        // SAFETY: as `lane_body`; no lane body runs here.
        let body = unsafe { &mut *self.tier().tier_lane.get() };
        if !body.count_entry() {
            return true;
        }
        self.promote(self.priced_runs());
        !self.compiling()
    }

    /// Counts an entry of the view's body (`LaneBody::entries`), which prices its next promotion.
    fn count_entry(&self) {
        // SAFETY: as `lane_body`; no lane body runs here.
        let body = unsafe { &mut *self.tier().tier_lane.get() };
        body.count_entry();
    }

    /// The compile a decided promotion began: its work's outcome makes the body (`body_after`). Where the mode's
    /// lifetimes budget affords no compile, the decision is abandoned, and the body stays where it is.
    fn run_compile(
        &self,
        codes: &mut tier_machine::Codes,
        entry: LaneRow,
        work: impl FnOnce() -> crate::compiled::LaneBodyOutcome,
    ) -> bool {
        if !self.affords_compile() {
            self.abandon_compile();
            return false;
        }
        crate::compiled::base_region::count(crate::compiled::base_region::Event::BodyCompile);
        let outcome = work();
        let ops = self.records.len() as u64;
        self.body_after(codes, entry, outcome, ops)
    }

    /// Abandons the compile the memo began, where its work published no body: the body is at zero facts again.
    fn abandon_compile(&self) {
        // SAFETY: as `lane_body`; the compile's work has finished, and no lane body runs here.
        tier_machine::abandon(unsafe { &mut *self.tier().memo.get() });
    }

    /// The body a view's compile work came to (`LaneBodyOutcome`) makes of it, priced as `ops` ops: a published body
    /// installs (`install_published`); a base one leaves the body warming; a short or declined one is declined.
    /// Whether the body is still in the lane.
    fn body_after(
        &self,
        codes: &mut tier_machine::Codes,
        entry: LaneRow,
        outcome: crate::compiled::LaneBodyOutcome,
        ops: u64,
    ) -> bool {
        count_body_outcome(&outcome);
        match outcome {
            crate::compiled::LaneBodyOutcome::Published(published) => {
                self.respecialize_callers(codes);
                let installed = self.install_published(codes, entry, published, ops);
                self.bump_body_epoch();
                installed
            }
            // A b-jit body serves a base one better (the entry stitches that body,
            // `Vm::base_body_work`), and the u-jit body waits.
            crate::compiled::LaneBodyOutcome::Base => {
                self.abandon_compile();
                true
            }
            crate::compiled::LaneBodyOutcome::Short => {
                self.tier().history.set(LaneBodyHistory {
                    short: true,
                    ..self.tier().history.get()
                });
                self.declined_compile();
                false
            }
            crate::compiled::LaneBodyOutcome::Declined => {
                self.declined_compile();
                false
            }
        }
    }

    /// A compile the view declined: counted as dropped bodies when it had lifetimes, and its decline reason taken into
    /// the view's stats. The body is declined from here on, and its compile abandoned.
    fn declined_compile(&self) {
        if self.tier().history.get().lifetimes > 0 {
            crate::dispatch_fast::lane_body_stats::decline("dropped bodies");
        }
        self.tier()
            .body_stats
            .declined
            .set(crate::dispatch_fast::lane_body_stats::take_decline());
        self.abandon_compile();
        self.tier().history.set(LaneBodyHistory {
            declined: true,
            ..self.tier().history.get()
        });
        self.bump_body_epoch();
    }

    /// Moves the body epoch on: a state change that the view's attempts depend on, which relinks the back edges a refused
    /// loop compile left (`refuse_jump_in_lane`) so their sites ask again.
    fn bump_body_epoch(&self) {
        let epochs = &self.tier().body_epoch;
        epochs.set(epochs.get().wrapping_add(1));
        relink_refused_jumps(self.tier().refused_jumps.take());
    }

    /// Whether the tier model priced a compile of its body and found it would not pay
    /// (`LaneBodyOutcome::Unpaid`): its entries alone decide when it looks again.
    pub(crate) fn body_unpaid(&self) -> bool {
        self.tier().history.get().unpaid
    }

    /// The body of a function of a program with a loaded AOT image: `install` takes it from the image (`Vm::install_ahead_body`)
    /// at once, with no warm-up and no tier gate, since an image has no profiling phase. Its promotion is decided on the
    /// image's ops (`quick_ir`) at once, and it installs where the run's cap admits the depth the decision reached.
    /// Whether it has a body.
    pub(crate) fn install_ahead_lane_body(
        &self,
        codes: &mut tier_machine::Codes,
        entry: LaneRow,
        quick_ir: usize,
        install: impl FnOnce() -> Option<
            std::rc::Rc<quench_runtime::vm::engine_types::PublishedLaneMethod>,
        >,
    ) -> bool {
        self.settle_retired_body(codes);
        if self.installed().is_some() || self.declined_in_lane() {
            return !self.declined_in_lane();
        }
        self.promote(quench_rows::cost::Runs::MAX);
        if !self.compiling() {
            return false;
        }
        let outcome = install().map_or(
            crate::compiled::LaneBodyOutcome::Declined,
            crate::compiled::LaneBodyOutcome::Published,
        );
        self.body_after(codes, entry, outcome, quick_ir.max(1) as u64)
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
        O::Base => Event::BodyBase,
    });
}
