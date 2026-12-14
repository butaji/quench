//! A lane body's publication: the prologue and pinned entry a published body takes over, and the
//! callers that compiled against the body before.

use super::*;
use crate::dispatch_fast::rewrite;
use quench_runtime::vm::engine_types::LaneRow;
use quench_runtime::vm::tier_machine::TierState;

#[quench_macros::ext(LaneViewPublishOps)]
impl LaneView {
    /// Its body published: each caller that compiled against the one before, or against
    /// none, specializes again at its next entry and calls this one by its entry
    /// (`compiled::DirectCallee`). A caller's running body keeps its code (`retired`).
    fn respecialize_callers(&self) {
        let callers = self.tier().callers.take();
        // A caller's code keeps running while it waits to specialize again (a loop it entered
        // never returns to its entry), and calls through the lane's helper until then: its
        // demand outlives this body, so a later recompile of it is still wanted whatever its length.
        if !callers.is_empty() {
            self.tier().history.set(LaneBodyHistory {
                demanded: true,
                ..self.tier().history.get()
            });
        }
        for caller in callers {
            unsafe { &*caller }.respecialize();
        }
    }

    /// The body a just published method makes of this view.
    pub(crate) fn specialized(
        &self,
        entry: LaneRow,
        method: std::rc::Rc<quench_runtime::vm::engine_types::PublishedLaneMethod>,
        tier: quench_runtime::jit_mode::Tier,
        recompiles: u8,
        stuck: LaneLeaves,
    ) -> LaneBody {
        let tier_prologue = self.take_prologue(entry, &method);
        self.tier().history.set(LaneBodyHistory {
            optimize: false,
            ..self.tier().history.get()
        });
        self.pin_native_entry(&method, tier);
        self.entry.reset_evidence();
        LaneBody::Specialized {
            method,
            tier_prologue,
            leaves_at: std::cell::Cell::new(LaneLeaves::NONE),
            completed: std::cell::Cell::new(false),
            recompiles,
            stuck,
        }
    }

    /// The prologue a published body takes over: where its entry pays for itself, the lane's entry
    /// handler; otherwise the view leaves the tier and keeps its prologue.
    fn take_prologue(
        &self,
        entry: LaneRow,
        method: &std::rc::Rc<quench_runtime::vm::engine_types::PublishedLaneMethod>,
    ) -> *const () {
        // A body whose entry would not pay for itself serves native callers only
        // (`body_call_helper`, direct calls); the lane's own entries keep the records, and it
        // has no trial to run. A body native code calls (`called_by_bodies`) keeps the prologue:
        // a native caller that enters through the view's cell would otherwise run the records and
        // materialize its frames at each call.
        if self.called_by_bodies()
            || method
                .lease()
                .expect("a body just published is live")
                .amortizes_entry()
        {
            // SAFETY: as `claim_for_tier`; no handler reads the prologue now.
            unsafe {
                let prologue = &mut *self.prologue.get();
                let previous = prologue.handler();
                rewrite::detached(prologue, entry.handler(), rewrite::Rule::Install);
                previous
            }
        } else {
            self.release_from_tier();
            unsafe { (*self.prologue.get()).handler() }
        }
    }

    /// Pins a published body that calls only natively, and publishes it to the tier: native
    /// callers enter a closed body through the view's cell, and leave inside it through the pin.
    fn pin_native_entry(
        &self,
        method: &std::rc::Rc<quench_runtime::vm::engine_types::PublishedLaneMethod>,
        tier: quench_runtime::jit_mode::Tier,
    ) {
        if let Some(body) = method.lease().filter(|body| body.calls_only_natively()) {
            self.tier().pinned.borrow_mut().push(body);
            quench_runtime::vm::tier_machine::publish(
                &self.entry,
                TierState::Compiling,
                tier,
                method,
            );
        }
    }
}
