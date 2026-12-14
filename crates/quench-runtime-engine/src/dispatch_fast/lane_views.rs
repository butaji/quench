//! Lane view operations: activation shapes, lane recovery space and the lane view state.

use super::*;
use crate::dispatch_fast::rewrite;

#[quench_macros::ext(ActivationShapeOps1)]
impl ActivationShape {
    /// The window of `function`, when its parameters have registers: its registers, then its locals.
    fn of(function: &Function) -> Option<Self> {
        function
            .parameter_registers
            .map(|parameters| Self {
                registers: function.registers,
                locals: function.locals,
                parameters,
                params: function.params,
                initial: function.initial_register.value(),
                fill: entry_fill_known(function),
            })
    }
}

#[quench_macros::ext(LaneRecoverySpaceOps1)]
impl LaneRecoverySpace {
    /// Frames follow their parents. Take independent maxima: the deepest
    /// chain and the largest register window need not be the same chain. Each frame's window
    /// leaves the next one's context words past its registers (`lane_values::CONTEXT`).
    pub(crate) fn inlined(frames: &[crate::compiled::InlinedCall]) -> Self {
        let mut chains = smallvec::SmallVec::<[Self; 1]>::new();
        let mut space = Self::default();
        for frame in frames {
            let parent = frame
                .parent
                .map_or_else(Self::default, |parent| chains[parent]);
            let window =
                fill_room::<SCRIPT_FILL_BLOCK>(usize::from(frame.registers)) + lane_values::CONTEXT;
            let chain = Self {
                values: parent.values + window,
                activations: parent.activations + 1,
            };
            space.values = space.values.max(chain.values);
            space.activations = space.activations.max(chain.activations);
            chains.push(chain);
        }
        space
    }

    /// Room for `registers` frame slots past the caller's, which a body's rows name beyond its inlined windows (its scratch).
    pub(crate) fn reaching(self, registers: usize) -> Self {
        if registers == 0 {
            self
        } else {
            Self {
                values: self.values.max(fill_room::<SCRIPT_FILL_BLOCK>(registers)),
                ..self
            }
        }
    }
}

#[quench_macros::ext(LaneViewOps2)]
impl LaneView {
    /// The specialized frameless body, if there is one.
    #[inline(always)]
    fn body_view_in_lane(&self) -> Option<std::rc::Rc<crate::compiled::LaneMethod>> {
        // SAFETY: this view is read on its VM's thread. Clone the code owner before
        // execution or recovery can reenter and change the view's publication.
        match unsafe { &*self.tier().tier_lane.get() } {
            LaneBody::Specialized { method, .. } => method.lease(),
            LaneBody::Unspecialized { .. } | LaneBody::Declined => None,
        }
    }

    /// The published closed body a direct caller pins (`compiled::DirectCallee::method`, `body`), which a
    /// caller of the function itself, or of one with none, leaves to the entry cell it calls through
    /// (the stub enters nothing).
    fn pinned_callee(
        &self,
        own: bool,
    ) -> (
        Option<std::rc::Rc<crate::compiled::PublishedLaneMethod>>,
        Option<std::rc::Rc<crate::compiled::LaneMethod>>,
    ) {
        let method = self.published_lane_body().filter(|_| !own);
        let body = method
            .as_ref()
            .and_then(|method| method.lease())
            .filter(|body| body.calls_only_natively());
        if body.is_some() {
            (method, body)
        } else {
            (None, None)
        }
    }

    /// The body its entry cell holds, which every caller enters through the cell's one entry
    /// word: `None` while the cell holds the stub (no closed body is published, or it retired),
    /// whose entries take `lane_body` or the warming path. Owned as `lane_body` owns it, so a
    /// reentrant change of the publication leaves the run its code.
    fn cell_body(&self) -> Option<std::rc::Rc<crate::compiled::LaneMethod>> {
        let cell = &self.entry;
        self.entry_published().then(|| {
            let body = cell.body.get() as *const crate::compiled::LaneMethod;
            // SAFETY: a published cell's `body` is `Rc::as_ptr` of the body `pinned` keeps
            // (`EntryCell::publish`); the strong count taken here is the run's own.
            unsafe {
                std::rc::Rc::increment_strong_count(body);
                std::rc::Rc::from_raw(body)
            }
        })
    }

    /// The body its entry cell holds, borrowed: the view pins every body it published until it
    /// drops (`pinned`), and the program store keeps the view alive through any lane run, so a
    /// run needs no count of its own, and a retirement during the run only unlinks the entry.
    #[inline(always)]
    fn cell_method(&self) -> Option<&crate::compiled::LaneMethod> {
        // SAFETY: a published cell's `body` is `Rc::as_ptr` of a body `pinned` keeps (`EntryCell::publish`).
        self.entry_published()
            .then(|| unsafe { &*(self.entry.body.get() as *const crate::compiled::LaneMethod) })
    }

    /// Whether its prologue says the body reads its receiver (`claim_for_tier`'s `binds_this`).
    #[inline(always)]
    fn binds_this(&self) -> bool {
        // SAFETY: the lane runs on the view's thread; nothing writes the prologue during a call.
        unsafe { (*self.prologue.get()).b != 0 }
    }

    /// Whether its entry cell holds a published body rather than the stub.
    #[inline(always)]
    fn entry_published(&self) -> bool {
        // The body word, not the entry word: the stub is a private function whose address the
        // linker may fold into more than one copy, so comparing entry words by identity reports
        // a withdrawn cell as published (and a published body's pointer as absent).
        self.entry.body.get() != 0
    }

    /// Whether a lane call of it enters its published body (`enter_cell_body_in_lane`): one whose entry pays for
    /// itself (`LaneMethod::amortizes`). A body that does not serves native callers only (`LaneView::specialized`):
    /// the lane's call runs the callee in records, which costs a tiny method less than the body's entry.
    /// The body is the witness the call carries on (`enter_cell_body_in_lane` takes it, asking nothing again).
    #[inline(always)]
    fn entered_cell_body(&self) -> Option<&crate::compiled::LaneMethod> {
        self.cell_method().filter(|method| method.amortizes)
    }

    /// The address of its entry cell, which native callers name (`compiled::DirectCallee::cell`).
    pub(crate) fn entry_cell(&self) -> usize {
        std::ptr::from_ref(&self.entry).addr()
    }

    /// The publication of the specialized body, which a direct caller holds
    /// (`compiled::DirectCallee::method`).
    fn published_lane_body(&self) -> Option<std::rc::Rc<crate::compiled::PublishedLaneMethod>> {
        // SAFETY: as `lane_body`.
        match unsafe { &*self.tier().tier_lane.get() } {
            LaneBody::Specialized { method, .. } => Some(method.clone()),
            _ => None,
        }
    }

    /// A specialized body whose publication a lifecycle edge retired
    /// (`ProgramStore::retire_dead_native_calls`) warms again: its prologue takes back the
    /// tier's handler.
    fn settle_retired_body(&self) {
        // SAFETY: as `lane_body`; settling runs no lane body.
        let body = unsafe { &mut *self.tier().tier_lane.get() };
        if let LaneBody::Specialized {
            method,
            tier_prologue,
            ..
        } = body
            && !method.is_published()
        {
            // SAFETY: as `claim_for_tier`; the prologue's handler runs no more for this entry.
            unsafe { rewrite::detached(&mut *self.prologue.get(), *tier_prologue, rewrite::Rule::Retire) };
            self.drop_body(body);
        }
    }

    /// Whether its body specializes again at its next entry: it left too often, or its quick body (an ahead
    /// image's included) repaid the optimizing compile (`optimize_due`).
    #[inline(always)]
    pub(crate) fn respecializes(&self) -> bool {
        // SAFETY: as `lane_body`.
        matches!(unsafe { &*self.tier().tier_lane.get() }, LaneBody::Unspecialized { recompiles, .. } if *recompiles > 0 || self.optimize_due())
    }

    /// The own-field hint of the field record at `pc`, as the layout id (`Object::hint_shape`)
    /// of the receiver it last answered: what a specializer guards in one compare to read the
    /// record's storage form with no test (`NativeFieldLoad::formed`).
    /// `None` where the record holds no own hint, or is no hinted field record.
    pub(crate) fn own_field_hint(&self, pc: usize) -> Option<u32> {
        let pc = u32::try_from(pc).ok()?;
        if !self.field_records.contains(&pc) {
            return None;
        }
        // SAFETY: each listed record's operand is `field` (`holds_field_hint`).
        let shape = unsafe { (*self.records[pc as usize].get()).operand.field.shape };
        (shape < HOLDER_HINT).then_some(shape)
    }

    /// How many of its records hold an own-field hint. Profiled builds derive no lane views,
    /// so only the unprofiled test reads it.
    #[cfg(all(test, not(quench_profiled)))]
    pub(crate) fn held_field_hints(&self) -> usize {
        self.held_hints(&self.field_records)
    }

    /// How many of its by-name loads hold a global-object hint (`name_row`).
    #[cfg(all(test, not(quench_profiled)))]
    pub(crate) fn held_name_hints(&self) -> usize {
        self.held_hints(&self.name_records)
    }

    #[cfg(all(test, not(quench_profiled)))]
    fn held_hints(&self, pcs: &[u32]) -> usize {
        pcs.iter()
            // SAFETY: each listed record's operand is `field` (`holds_field_hint`).
            .filter(|&&pc| unsafe { (*self.records[pc as usize].get()).operand.field.shape } != quench_runtime::vm::NO_FIELD_RECEIVER)
            .count()
    }

    /// The record a frameless activation starts at: the first, or the tier prologue.
    #[inline(always)]
    fn start(&self) -> Ip {
        self.start.get()
    }

    /// Starts the function's frameless activations at the tier prologue, which enters the
    /// JavaScript tier with its `params` parameters (the tier prologue row (`PrologueFrame::tier_prologue`)). Its fields: `imm`
    /// the function, `a` its parameter count, `b` whether it binds `this` (the body entry row (`PrologueFrame::body_entry`)).
    fn claim_for_tier(&self, row: LaneRow, function: u32, params: u16, binds_this: bool) {
        let prologue = self.prologue.get();
        let mut record = LaneInstruction::detached(
            row.handler(),
            params,
            LaneOperand { imm: function },
            NO_CALL_LINK,
        );
        record.b = u16::from(binds_this);
        // SAFETY: the lane runs on the view's thread, and nothing reads the prologue while
        // the start does not name it.
        unsafe { *prologue = record };
        self.start.set(prologue.cast_const());
    }

    /// Whether a call's resolution claims the prologue for the lane tier: while its body warms
    /// (a hot loop may start its compile before any call resolves it, `loop_retire_in_lane`)
    /// and nothing claimed it yet. A specialized body's prologue already enters it, and any
    /// other body (declined, retired, or serving native callers only) runs its function in
    /// the lane; claiming again would take the prologue back to the tier prologue row (`PrologueFrame::tier_prologue`).
    fn tier_unclaimed_in_lane(&self) -> bool {
        self.warming() && self.start.get() != self.prologue.get().cast_const()
    }

    /// Starts activations at the tier prologue again, which `claim_for_tier` wrote.
    fn reclaim_for_tier(&self) {
        // A function no call claimed (`LaneView::claim_for_tier`) has no prologue to start at.
        // SAFETY: as `claim_for_tier`.
        if unsafe { (*self.prologue.get()).handler() }.is_null() {
            return;
        }
        self.start.set(self.prologue.get().cast_const());
    }
}

/// The lane view of `function` in the context's views table, where the table derived one: the view
/// an entry of `function` runs in.
///
/// # Safety
/// `cx` is a live lane context, whose views table outlives the lane run.
pub(super) unsafe fn own_view_in_lane<'a>(cx: *mut LaneContext, function: u32) -> Option<&'a LaneView> {
    // SAFETY: as the caller promises.
    unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
}
