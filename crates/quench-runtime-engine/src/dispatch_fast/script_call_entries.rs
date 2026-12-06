//! Script call entries: the linked call entries of a call site and their cross-program variants.

use super::*;

#[quench_macros::ext(DispatchFastScriptCalls)]
impl Vm {
    /// The lane's `this` for frame `frame` (`LaneContext::this`).
    pub(crate) fn frame_lane_this(&self, frame: usize) -> Value {
        let frame = &self.call_stack.frames[frame];
        if frame.fixed_this {
            frame.this
        } else {
            Value::DELETED
        }
    }

    /// The cached frameless target of a lane call to `callee`, if resolved, in place: its
    /// cache entry, which a call reads field by field
    /// where it uses them rather than holding a copy in registers. The cache is boxed, so
    /// the entry stays put; it holds this target until the next resolution or collection
    /// replaces it, which no activation makes.
    #[inline(always)] // AUDIT(TOD-2539 #66) open work order (do it, then delete this comment; never delete it unfixed): Express the script_call_* misses as staged miss plans generated with generated_row!; this lookup should feed those plans.
    fn script_call_entry(&self, callee: Value) -> Option<*const ScriptCallTarget> {
        self.script_call_index(callee).map(|index| {
            &self.lanes.lane_stack.resolved.script_targets[index] as *const ScriptCallTarget
        })
    }

    /// The index of `script_call_entry`'s entry in `LaneStack::resolved.script_targets`.
    #[inline(always)]
    fn script_call_index(&self, callee: Value) -> Option<usize> {
        let set = self.lanes.lane_stack.resolved.script_targets.set(callee)?;
        // The set's two ways, tested in turn: an array iterator here compiled to an
        // out-of-line search on every call.
        let other = set | 1;
        if self.script_call_holds(set, callee) {
            Some(set)
        } else {
            self.script_call_holds(other, callee).then_some(other)
        }
    }

    /// Whether `LaneStack::resolved.script_targets` entry `index` holds `callee`'s target for this
    /// generation and the running program.
    #[inline(always)]
    fn script_call_holds(&self, index: usize, callee: Value) -> bool {
        self.lanes
            .lane_stack
            .resolved
            .script_targets
            .entries
            .get(index)
            .is_some_and(|cached| {
                cached.callee == callee && cached.admission.admits(self.lanes.lane_stack.admission)
            })
    }

    /// `script_call_entry` for the call record whose hint is `link` (`LaneInstruction::call_link`):
    /// the entry it names when that holds `callee`'s target, which skips the set's hash, else
    /// the set's, which the hint names from then on. A cache that grew or another callee only
    /// costs the hash again.
    #[inline(always)]
    fn linked_script_call_entry(
        &mut self,
        callee: Value,
        link: &std::cell::Cell<u16>,
    ) -> Option<*const ScriptCallTarget> {
        let linked = link_index(link.get());
        let index = if self.script_call_holds(linked, callee) {
            linked
        } else {
            let index = match self.script_call_index(callee) {
                Some(index) => index,
                None => self.relink_site_closure(callee, linked)?,
            };
            // The callee in hand joins the site's record (`LaneStack::call_sites`): the entry it
            // linked may hold another site's callee since, so only the record names its own.
            self.note_linked_callee(link, index);
            // The entry count stays below `NO_CALL_LINK` (`SCRIPT_CALL_TARGETS`).
            link.set(index as u16);
            index
        };
        // SAFETY: `script_call_holds` found the entry within the cache.
        Some(unsafe {
            self.lanes
                .lane_stack
                .resolved
                .script_targets
                .entries
                .get_unchecked(index)
        } as *const ScriptCallTarget)
    }

    /// `linked_script_call_entry`'s target for a closure no cache set holds: a fresh closure
    /// of the site's linked function, relinked in place, out of line, since a polymorphic
    /// site's every miss would otherwise carry it.
    #[cold]
    #[inline(never)]
    fn relink_site_closure(&mut self, callee: Value, linked: usize) -> Option<usize> {
        // The only entry creation a run with `script_calls` off could reach: refused here, so a
        // linked entry never reaches a handler while the lane admits no script calls
        // (`set_script_calls` sets `Admission::NO_SCRIPT_CALLS`, which `script_call_holds` tests).
        if !self.lanes.lane_stack.script_calls_allowed() {
            return None;
        }
        // Only a call-only closure (`Value::known_closure`) takes the known form.
        if callee.as_known_closure().is_some()
            && let Some(index) = self.relink_known_closure(callee, linked)
        {
            return Some(index);
        }
        self.relink_closure(callee, linked)
    }

    /// The site record of `link` notes entry `index`'s callee (`Vm::note_site_callee`) where a tier may
    /// run. A polymorphic site's steady state re-notes the callees it alternates between: one compare of
    /// `LaneStack::linked` finds them noted, as the interpreter's own link test costs.
    #[inline(always)]
    fn note_linked_callee(&self, link: &std::cell::Cell<u16>, index: usize) {
        if !self.lanes.execution_mode.compiles() {
            return;
        }
        let address = std::ptr::from_ref(link).addr();
        // SAFETY: the caller resolved `index` within the cache.
        let callee = unsafe {
            self.lanes
                .lane_stack
                .resolved
                .script_targets
                .entries
                .get_unchecked(index)
        }
        .callee;
        if self.lanes.lane_stack.linked[noted_slot(address, index as u32)].get()
            != (address, callee)
        {
            self.note_linked_callee_slow(address, link, index);
        }
    }

    #[cold]
    #[inline(never)]
    fn note_linked_callee_slow(&self, address: usize, link: &std::cell::Cell<u16>, index: usize) {
        let current = &self.lanes.lane_stack.resolved.script_targets.entries[index];
        // Where no tier runs, no region reads the record: the pair is marked only.
        if self.tier_may_run(crate::compiled::admission::Tier::ANY) {
            self.note_site_callee(
                link,
                crate::compiled::CallTarget {
                    callee: crate::compiled::CalleeBinding::Identity(current.callee),
                    function: current.function,
                },
            );
        }
        self.lanes.lane_stack.linked[noted_slot(address, index as u32)]
            .set((address, current.callee));
    }

    /// `script_call_entry` of a callee of another program than the running one, whose
    /// targets `LaneStack::resolved.cross_targets` holds (`script_call_cross_miss`).
    #[inline(always)]
    fn cross_call_index(&self, callee: Value) -> Option<usize> {
        let set = self.lanes.lane_stack.resolved.cross_targets.set(callee)?;
        // The set's two ways, tested in turn, as `script_call_index` does.
        if self.cross_call_holds(set, callee) {
            Some(set)
        } else {
            self.cross_call_holds(set | 1, callee).then_some(set | 1)
        }
    }

    /// Whether `LaneStack::resolved.cross_targets` entry `index` holds `callee`'s target for this
    /// generation, for a caller in another program than the callee's.
    #[inline(always)]
    fn cross_call_holds(&self, index: usize, callee: Value) -> bool {
        self.lanes
            .lane_stack
            .resolved
            .cross_targets
            .entries
            .get(index)
            .is_some_and(|cached| {
                cached.callee == callee
                    && cached
                        .admission
                        .admits_across(self.lanes.lane_stack.admission)
            })
    }

    /// `cross_call_entry` for the call record whose hint is `link` (`LaneInstruction::call_link`),
    /// as `linked_script_call_entry` is for the running program's targets: the entry the hint
    /// names when it holds `callee`'s target, else the set's, which the hint names from then on.
    #[inline(always)]
    fn linked_cross_call_entry(
        &self,
        callee: Value,
        link: &std::cell::Cell<u16>,
    ) -> Option<*const ScriptCallTarget> {
        let linked = usize::from(link.get());
        let index = if self.cross_call_holds(linked, callee) {
            linked
        } else {
            let index = self.cross_call_index(callee)?;
            // The entry count stays below `NO_CALL_LINK` (`SCRIPT_CALL_TARGETS`).
            link.set(index as u16);
            index
        };
        // SAFETY: `cross_call_holds` found the entry within the cache.
        Some(unsafe {
            self.lanes
                .lane_stack
                .resolved
                .cross_targets
                .entries
                .get_unchecked(index)
        } as *const ScriptCallTarget)
    }

    /// `cross_call_index`'s entry, in place.
    #[inline(always)]
    fn cross_call_entry(&self, callee: Value) -> Option<*const ScriptCallTarget> {
        self.cross_call_index(callee).map(|index| {
            &self.lanes.lane_stack.resolved.cross_targets[index] as *const ScriptCallTarget
        })
    }

    /// Whether `callee` activates as `function` in place, in the active program, with an
    /// ordinary `this`: the facts an inlined frame's recovery relies on
    /// (`body_inlined_activation_in_lane`), admitted once when its body is published; a
    /// lifecycle edge retires the body before they can expire.
    pub(crate) fn inlined_target_admitted_in_lane(
        &mut self,
        code: &ResidualProgram,
        callee: Value,
        function: u32,
    ) -> bool {
        self.resolve_script_call_target(code, callee)
            .is_some_and(|target| {
                target.program() == self.program_state.active_program
            && target.function == function
            && target.entry.activates_registers_only()
            // An arrow that reads none of its maker's bindings has no receiver to bind.
            && (target.this_binding.binds_receiver() || (target.this_binding == ThisBinding::Lexical
                && !quench_runtime::bytecode::arrow_chain_reads_implicit_bindings(code, function)))
            })
    }

    /// Resolve and cache `callee` as a lane call target: frameless when its activation is its
    /// registers (`CallPlan::registers_only`), else a `CallEntry::Frame` entry, so its calls
    /// take a frame without resolving it again.
    #[inline(never)]
    pub(crate) fn resolve_script_call_target(
        &mut self,
        code: &ResidualProgram,
        callee: Value,
    ) -> Option<ScriptCallTarget> {
        self.resolve_call_target_in_lane(code, callee, false)
    }
}
