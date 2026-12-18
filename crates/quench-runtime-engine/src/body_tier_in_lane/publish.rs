//! A lane body's publication: the prologue and pinned entry a published body takes over, and the
//! callers that compiled against the body before.

use super::*;
use crate::compiled::admission::EntryDemand;
use crate::dispatch_fast::proof::Why;
use crate::dispatch_fast::rewrite;
use quench_rows::cost::DependencyClass;
use quench_runtime::vm::back_pressure::BackPressure;
use quench_runtime::vm::engine_types::{LaneResidual, LaneRow, PublishedLaneMethod};
use quench_runtime::vm::tier_machine;
use std::rc::Rc;

#[quench_macros::ext(LaneViewPublishOps)]
impl LaneView {
    /// Its body published: each caller that compiled against the one before, or against
    /// none, specializes again at its next entry and calls this one by its entry
    /// (`compiled::DirectCallee`). A caller's running body keeps its code (`retired`).
    fn respecialize_callers(&self, codes: &mut tier_machine::Codes) {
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
            unsafe { &*caller }.respecialize(codes);
        }
    }

    /// Installs a just-published method as the view's body: the residual enters the program's body memo at the depth its
    /// compile decided (`tier_machine::install`), its prologue takes the lane's entry handler where the body pays, and a
    /// body native code calls alone is published to the entry cell. Whether it installed; a residual the cap
    /// does not admit is abandoned.
    pub(crate) fn install_published(
        &self,
        codes: &mut tier_machine::Codes,
        entry: LaneRow,
        method: Rc<PublishedLaneMethod>,
        ops: u64,
    ) -> bool {
        let tier_prologue = self.begin_published_install(entry, &method);
        let certificate = method.lease().expect("a body just published is live").certificate;
        let residual = LaneResidual {
            unit: self.unit_for(
                ops,
                method
                    .lease()
                    .map_or(DependencyClass::Feedback, |body| body.dependency_class()),
            ),
            method: method.clone(),
            tier_prologue,
            leaves_at: std::cell::Cell::new(LaneLeaves::NONE),
            certificate,
        };
        // SAFETY: as `lane_body`; installing runs no lane body.
        let memo = unsafe { &mut *self.tier().memo.get() };
        match tier_machine::install(memo, codes, self.function, residual, self.cap) {
            Ok(installed) => self.set_resident(Some(installed)),
            Err(_) => {
                tier_machine::abandon(memo);
                return false;
            }
        }
        self.pin_native_entry(&method);
        true
    }

    /// Takes the prologue a just-published body installs with, and clears the evidence and the
    /// declined mark the body it replaces left behind.
    fn begin_published_install(&self, entry: LaneRow, method: &Rc<PublishedLaneMethod>) -> *const () {
        let tier_prologue = self.take_prologue(entry, method);
        self.entry.reset_evidence();
        self.tier().history.set(LaneBodyHistory {
            declined: false,
            pressure: BackPressure::default(),
            completed_pressure: BackPressure::default(),
            ..self.tier().history.get()
        });
        tier_prologue
    }

    /// The prologue a published body takes over: where its entry pays for itself, the lane's entry
    /// handler; otherwise the view leaves the tier and keeps its prologue.
    fn take_prologue(&self, entry: LaneRow, method: &Rc<PublishedLaneMethod>) -> *const () {
        // A body whose entry would not pay for itself serves native callers only (`body_call_helper`, direct calls);
        // the lane's own entries keep the records. A body native code calls (`called_by_bodies`) keeps the prologue:
        // a native caller that enters through the view's cell would otherwise run the records and
        // materialize its frames at each call.
        if EntryDemand::of(self.called_by_bodies(), || {
            method
                .lease()
                .expect("a body just published is live")
                .amortizes_entry()
        }).pays() {
            // SAFETY: as `claim_for_tier`; no handler reads the prologue now.
            unsafe {
                let prologue = &mut *self.prologue.get();
                let previous = prologue.handler();
                rewrite::detached(prologue, entry.handler(), Why::INSTALL.rule());
                previous
            }
        } else {
            self.release_from_tier();
            unsafe { (*self.prologue.get()).handler() }
        }
    }

    /// Pins an installed body that calls only natively, and publishes it to the entry cell: native callers enter a
    /// closed body through the view's cell, and leave inside it through the pin.
    fn pin_native_entry(&self, method: &Rc<PublishedLaneMethod>) {
        if let Some(body) = method.lease().filter(|body| body.calls_only_natively()) {
            self.tier().pinned.borrow_mut().push(body);
            if let Some(live) = self.installed() {
                tier_machine::publish(&self.entry, live);
            }
        }
    }
}
