//! ProgramStore: lane views.

use super::*;
use crate::vm::tier_policy::{Depth, Unit, promotion_due};

impl ProgramStore {
    #[inline]
    pub(super) fn entry_in_lane(&self, id: ProgramId) -> Option<&ProgramEntry> {
        self.entry(id)
    }

    /// Drop the lane views `id` derived (`LaneViews`); a later interpreted run derives them
    /// again. The caller ensures no lane run of `id` holds their records.
    pub fn release_lane_views(&mut self, id: ProgramId) {
        if let Some(entry) = self.entry_mut(id) {
            entry.views_in_lane = LaneViews::default();
        }
    }

    pub fn enable_ahead_lane_bodies(&mut self) {
        self.js_jit_lane_methods_enabled = true;
    }

    /// The epoch program contexts are derived at (`context_epoch`).
    #[inline]
    pub fn context_epoch(&self) -> u64 {
        self.context_epoch
    }

    /// Makes every program context derive again: the VM changed what they read beside the
    /// store (a cache layout, the field cache table).
    pub(in crate::vm) fn bump_context_epoch(&mut self) {
        self.context_epoch += 1;
    }

    /// Program `id`'s lane view table if it was made (`program_in_lane` makes it).
    pub fn made_lane_views(&self, id: ProgramId) -> Option<&[LaneViewCell]> {
        self.entry(id)?
            .views_in_lane
            .table
            .get()
            .map(|table| &table[..])
    }

    /// What a lane running program `id` reads of it, from one look at its entry: its
    /// residual, lane views (`views_in_lane`) and constants (`constants`).
    #[inline(always)]
    pub(in crate::vm) fn program_in_lane(
        &self,
        id: ProgramId,
    ) -> Option<(&ResidualProgram, &[LaneViewCell], &[Value])> {
        let entry = self.entry(id)?;
        Some((
            &entry.residual,
            entry.views_in_lane.of(&entry.residual),
            &entry.constants[..],
        ))
    }

    #[quench_macros::test_visible]
    /// Invalidates every lane view's bindings to shape IDs: compaction renumbered
    /// the IDs held by field hints and native own-field descriptors.
    pub(in crate::vm) fn invalidate_shape_bindings(&mut self) {
        for entry in self.programs.iter().flatten() {
            entry.views_in_lane.invalidate_shape_bindings(&mut self.codes);
        }
    }

    /// Clears every lane view's global-object hints of its by-name loads
    /// (`LaneView::clear_name_hints`): the global lexical names they read past changed.
    pub(in crate::vm) fn clear_global_name_hints(&self) {
        for entry in self.programs.iter().flatten() {
            for view in entry.views_in_lane.arena.borrow().iter().flatten() {
                view.clear_name_hints();
            }
        }
    }

    /// Resets the hint of the record at `pc` of `function`'s lane view, in every program that derived one, to generic
    /// (`rewrite::field_hint`, `Retire`): a field or by-name site whose fact retired.
    pub(in crate::vm) fn reset_field_hint(&self, function: u32, pc: u32) {
        for entry in self.programs.iter().flatten() {
            if let Some(view) = entry.views_in_lane.derived(function) {
                crate::vm::rewrite::field_hint::<crate::vm::rewrite::Retire>(view, pc, crate::vm::rewrite::UNCONDITIONAL);
            }
        }
    }

    /// `LaneView::reform_allocations` on `function`'s derived view of program `id`.
    pub(in crate::vm) fn reform_allocations<'p>(
        &self,
        id: ProgramId,
        function: u32,
        placed: &dyn Fn(u32) -> Option<&'p crate::staged::lifetime::Placed>,
    ) {
        let Some(entry) = self.entry_in_lane(id) else {
            return;
        };
        if let Some(view) = entry.views_in_lane.derived(function) {
            view.reform_allocations(placed);
        }
    }

    /// Gives every lane view's operator records that read a speculative int32 register their
    /// checked forms (`LaneView::retire_int_speculation`): an update of one overflowed.
    pub(in crate::vm) fn retire_int_speculation(&self) {
        for entry in self.programs.iter().flatten() {
            for view in entry.views_in_lane.arena.borrow().iter().flatten() {
                view.retire_int_speculation();
            }
        }
    }

    /// `LaneView::rewrite_rows` on every lane view of every program.
    pub(in crate::vm) fn rewrite_lane_rows<
        R: crate::vm::rewrite::RuleSite,
        M: Fn(crate::vm::engine_types::RowKind) -> Option<crate::vm::engine_types::LaneRow>,
    >(
        &self,
        map: &M,
        assumed: quench_rows::guard::Assumes<R::Needs>,
    ) {
        for entry in self.programs.iter().flatten() {
            for view in entry.views_in_lane.arena.borrow().iter().flatten() {
                view.rewrite_rows::<R>(map, assumed);
            }
        }
    }

    /// A program's lane views by function, derived on first use.
    pub fn views_in_lane(&self, id: ProgramId) -> Option<&[LaneViewCell]> {
        let entry = self.entry_in_lane(id)?;
        Some(entry.views_in_lane.of(&entry.residual))
    }

    /// What a lane run's context reads of program `id` (`Vm::lane_context`), from one look at
    /// its entry: its lane views (`lane_views`, none for a program the store does not hold) and
    /// its constants (`constants`).
    #[inline(always)]
    pub fn tables_in_lane(&self, id: ProgramId) -> (&[LaneViewCell], &[Value]) {
        let Some(entry) = self.entry(id) else {
            return (&[], &[]);
        };
        (
            entry.views_in_lane.of(&entry.residual),
            &entry.constants[..],
        )
    }

    /// The lane view a general-loop entry of `function` runs with. A function that may loop
    /// gets it at its first entry; any other once its deferred runs are complete
    /// (`WARMUP_RUNS`), so code that runs a few times without looping (a module
    /// body) runs on the general path instead of first deriving a view of every instruction,
    /// which costs more than those runs. A function still unlowered derives from its unlowered
    /// record once a live frame of it blocked its lowering (`ResidualProgram::tier0_blocked`), as
    /// a lane call does: a recursion entered from the general loop otherwise never reaches the lane.
    pub fn entry_lane_view<'s>(
        &'s self,
        id: ProgramId,
        function: u32,
        may_loop: impl FnOnce(&crate::bytecode::Function) -> bool,
        derive: impl FnOnce(
            &crate::bytecode::Function,
            &[Value],
            crate::bytecode::ProgramKind,
            bool,
            &dyn Fn() -> Option<&'s std::rc::Rc<crate::compile::liveness::RegisterMasks>>,
            &[crate::bytecode::FieldSite],
        ) -> crate::vm::engine_types::LaneView,
    ) -> Option<*const crate::vm::engine_types::LaneView> {
        let entry = self.entry_in_lane(id)?;
        let view = entry
            .views_in_lane
            .of(&entry.residual)
            .get(function as usize)?;
        if let Some(view) = view.get() {
            return Some(view.as_ptr());
        }
        let code = entry.residual.function_get(function as usize)?;
        let runs = entry.unit_runs.get(function as usize)?.get();
        if !self.function_lane_due(runs) && !may_loop(code)
            || entry.residual.runs_tier0(function as usize)
                && !entry.residual.tier0_blocked(function as usize, runs, Depth::Lane, Depth::Lane, self.tiers())
        {
            return None;
        }
        Some(store_lane_view(entry, function, code, view, derive))
    }

    /// Whether a lane call may derive `function`'s view now: it has one, or its runs are due
    /// (`WARMUP_RUNS`), as `entry_lane_view` defers its entries. A deferred call takes the general
    /// path, whose activation counts its run.
    /// An unlowered function derives only where `unlowered` (`Vm::call_may_derive_in_lane`); where
    /// `now`, its deferred runs are skipped.
    pub(in crate::vm) fn call_may_derive_in_lane(
        &self,
        id: ProgramId,
        function: u32,
        unlowered: bool,
        now: bool,
    ) -> bool {
        let Some(entry) = self.entry_in_lane(id) else {
            return false;
        };
        let derived = entry.views_in_lane.derived(function).is_some();
        derived
            || entry
                .unit_runs
                .get(function as usize)
                .is_some_and(|runs| now || self.function_lane_due(runs.get()))
                && (unlowered || !entry.residual.runs_tier0(function as usize))
    }

    /// Whether a function with `runs` entries is due to derive its lane view (`Interpreter -> Lane`).
    fn function_lane_due(&self, runs: u32) -> bool {
        promotion_due(runs, Unit::Function, Depth::Interpreter, Depth::Lane, self.tiers())
    }

    pub fn view_in_lane<'s>(
        &'s self,
        id: ProgramId,
        function: u32,
        derive: impl FnOnce(
            &crate::bytecode::Function,
            &[Value],
            crate::bytecode::ProgramKind,
            bool,
            &dyn Fn() -> Option<&'s std::rc::Rc<crate::compile::liveness::RegisterMasks>>,
            &[crate::bytecode::FieldSite],
        ) -> crate::vm::engine_types::LaneView,
    ) -> Option<*const crate::vm::engine_types::LaneView> {
        let entry = self.entry_in_lane(id)?;
        let code = entry.residual.function_get(function as usize)?;
        let view = entry
            .views_in_lane
            .of(&entry.residual)
            .get(function as usize)?;
        Some(store_lane_view(entry, function, code, view, derive))
    }

    /// A view of `function` derived afresh from its bytecode and not stored, beside the view
    /// its runs settled (requickened records) if one was derived: the lane plan
    /// (`QUENCH_TRACE=bytecode=lanes`, `Vm::report_lane_plan`).
    pub fn plan_lane_view<'s>(
        &'s self,
        id: ProgramId,
        function: u32,
        derive: impl FnOnce(
            &crate::bytecode::Function,
            &[Value],
            crate::bytecode::ProgramKind,
            bool,
            &dyn Fn() -> Option<&'s std::rc::Rc<crate::compile::liveness::RegisterMasks>>,
            &[crate::bytecode::FieldSite],
        ) -> crate::vm::engine_types::LaneView,
    ) -> Option<(
        crate::vm::engine_types::LaneView,
        Option<&'s crate::vm::engine_types::LaneView>,
    )> {
        let entry = self.entry_in_lane(id)?;
        let code = entry.residual.function_get(function as usize)?;
        let live = || entry.residual.shared_register_root_masks(function);
        let fresh = derive(
            code,
            &entry.constants,
            entry.residual.kind,
            entry.residual.key_rule == crate::bytecode::KeyRule::TypedValue,
            &live,
            &entry.residual.field_sites,
        );
        Some((fresh, entry.views_in_lane.derived(function)))
    }

    /// A second view of `function` that `derive` makes from its code (an inlined view, N7), stored in
    /// the program's arena beside its own view, at an address fixed while the program holds it. The
    /// function's cell keeps its own view.
    pub fn store_extra_lane_view(
        &self,
        id: ProgramId,
        function: u32,
        derive: impl FnOnce(
            &crate::bytecode::Function,
            &[Value],
            crate::bytecode::ProgramKind,
            bool,
            &[crate::bytecode::FieldSite],
        ) -> Option<crate::vm::engine_types::LaneView>,
    ) -> Option<*const crate::vm::engine_types::LaneView> {
        let entry = self.entry_in_lane(id)?;
        let code = entry.residual.function_get(function as usize)?;
        let view = derive(
            code,
            &entry.constants,
            entry.residual.kind,
            entry.residual.key_rule == crate::bytecode::KeyRule::TypedValue,
            &entry.residual.field_sites,
        )?;
        Some(entry.views_in_lane.store(view).as_ptr().cast_const())
    }
}

/// A program's views go with their arena, and the lane's registrations of them (`forget_lane_views`).
impl Drop for super::LaneViews {
    fn drop(&mut self) {
        for chunk in self.arena.get_mut() {
            crate::vm::layer_hooks::forget_lane_views(chunk);
        }
    }
}
