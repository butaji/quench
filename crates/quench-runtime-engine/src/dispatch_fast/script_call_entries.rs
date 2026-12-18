//! Script call entries: the linked call entries of a call site and their cross-program variants.

use super::*;
use crate::dispatch_fast::proof::Why;

/// Linked call records the list holds before a retirement, so a long generation's links stay bounded.
pub const LINKED_CALLS: usize = 1 << 12;

/// A call record a table holds until the table retires it (`retire_requickens`): the record takes back
/// `row` at `site`, which lies in the view `view` starts.
pub(crate) trait Requickenable: Copy {
    /// The first record of the view the site lies in.
    fn view(&self) -> Ip;
    /// The call record the entry holds.
    fn site(&self) -> Ip;
    /// The row the record takes back when the table retires it.
    fn row(&self) -> LaneRow;
}

impl Requickenable for quench_runtime::vm::engine_types::ReadMemo {
    fn view(&self) -> Ip {
        self.view
    }
    fn site(&self) -> Ip {
        self.site
    }
    fn row(&self) -> LaneRow {
        call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::FULL as u16 }>()
    }
}

impl Requickenable for quench_runtime::vm::engine_types::LinkedCall {
    fn view(&self) -> Ip {
        self.view
    }
    fn site(&self) -> Ip {
        self.site
    }
    fn row(&self) -> LaneRow {
        self.unlinked
    }
}

/// Requickens each entry of `list` to its row and empties it (`Why::RETIRE`).
pub(crate) fn retire_requickens<T: Requickenable>(list: &mut Vec<T>) {
    for entry in list.drain(..) {
        // SAFETY: an entry's view is alive while the list holds it: a collection retires the list before it
        // frees any view (`Vm::finish_collection`).
        unsafe { requicken_at(entry.view(), entry.site(), entry.row(), Why::RETIRE) };
    }
}

/// Retires `list` when it holds `limit` entries, so a new entry fits: a bound on the list's memory.
pub(crate) fn retire_if_full<T: Requickenable>(list: &mut Vec<T>, limit: usize) {
    if list.len() >= limit {
        retire_requickens(list);
    }
}

/// Lists the call record `ip` of the running view as linked under `unlinked`, the row its link proof installs
/// (`RowOutcome::Requicken`): `retire_requickens` restores that row when the link's facts retire.
pub(super) fn hold_linked_call(cx: *mut LaneContext, ip: Ip, unlinked: LaneRow) {
    let vm = unsafe { vm(cx) };
    retire_if_full(&mut vm.lane_stack.resolved.linked_calls, LINKED_CALLS);
    // SAFETY: `cx` is the running lane's context, whose base is the first record of the view holding `ip`.
    let view = unsafe { (*cx).base };
    vm.lane_stack.resolved.linked_calls.push(quench_runtime::vm::engine_types::LinkedCall { view, site: ip, unlinked });
}

#[quench_macros::ext(DispatchFastScriptCalls)]
impl Vm {
    /// The lane's `this` for frame `frame` (`LaneContext::this`).
    pub(crate) fn frame_lane_this(&self, frame: usize) -> Value {
        let frame = &self.frames[frame];
        if frame.fixed_this {
            frame.this
        } else {
            Value::DELETED
        }
    }

    /// `script_call_entry` for the call record whose hint is `link` (`LaneInstruction::call_link`):
    /// the entry it names when that holds `callee`'s target, which skips the set's hash, else
    /// the set's, which the hint names from then on. A cache that grew or another callee only
    /// costs the hash again.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
            if self.execution.compiles() {
                self.note_linked_callee(link, index);
            }
            // The entry count stays below `NO_CALL_LINK` (`SCRIPT_CALL_TARGETS`).
            link.set(index as u16);
            index
        };
        // SAFETY: `script_call_holds` found the entry within the cache.
        Some(unsafe {
            self.lane_stack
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
        // The only entry creation a run with no script host could reach: refused here, so a
        // linked entry never reaches a handler while the lane admits no script calls
        // (`set_script_host_condition` sets `Admission::NO_SCRIPT_HOST`, whose change empties the targets).
        if !self.lane_stack.hosts_script_calls_allowed() {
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

    /// The site record of `link` notes entry `index`'s callee (`Vm::note_site_callee`) in every mode.
    /// A polymorphic site's steady state re-notes the callees it alternates between: one compare of
    /// `LaneStack::linked` finds them noted, as the interpreter's own link test costs.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn note_linked_callee(&self, link: &std::cell::Cell<u16>, index: usize) {
        let address = std::ptr::from_ref(link).addr();
        // SAFETY: the caller resolved `index` within the cache.
        let callee = unsafe {
            self.lane_stack
                .resolved
                .script_targets
                .entries
                .get_unchecked(index)
        }
        .callee;
        if self.lane_stack.linked[noted_slot(address, index as u32)].get() != (address, callee) {
            self.note_linked_callee_slow(address, link, index);
        }
    }

    #[cold]
    #[inline(never)]
    fn note_linked_callee_slow(&self, address: usize, link: &std::cell::Cell<u16>, index: usize) {
        let current = &self.lane_stack.resolved.script_targets.entries[index];
        self.note_site_callee(
            link,
            crate::compiled::CallTarget {
                callee: crate::compiled::CalleeBinding::Identity(current.callee),
                function: current.function,
            },
        );
        self.lane_stack.linked[noted_slot(address, index as u32)].set((address, current.callee));
    }

    /// `script_call_entry` of a callee of another program than the running one, whose
    /// targets `LaneStack::resolved.cross_targets` holds (`script_call_cross_miss`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn cross_call_index(&self, callee: Value) -> Option<usize> {
        let set = self.lane_stack.resolved.cross_targets.set(callee)?;
        // The set's two ways, tested in turn, as `script_call_index` does.
        if self.cross_call_holds(set, callee) {
            Some(set)
        } else {
            self.cross_call_holds(set | 1, callee).then_some(set | 1)
        }
    }

    /// Whether `LaneStack::resolved.cross_targets` entry `index` holds `callee`'s target for this
    /// generation, for a caller in another program than the callee's.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn cross_call_holds(&self, index: usize, callee: Value) -> bool {
        self.lane_stack
            .resolved
            .cross_targets
            .entries
            .get(index)
            .is_some_and(|cached| {
                cached.callee == callee && cached.admission.admits_across(self.lane_stack.admission)
            })
    }

    /// `cross_call_entry` for the call record whose hint is `link` (`LaneInstruction::call_link`),
    /// as `linked_script_call_entry` is for the running program's targets: the entry the hint
    /// names when it holds `callee`'s target, else the set's, which the hint names from then on.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
            self.lane_stack
                .resolved
                .cross_targets
                .entries
                .get_unchecked(index)
        } as *const ScriptCallTarget)
    }

    /// `cross_call_index`'s entry, in place.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn cross_call_entry(&self, callee: Value) -> Option<*const ScriptCallTarget> {
        self.cross_call_index(callee)
            .map(|index| &self.lane_stack.resolved.cross_targets[index] as *const ScriptCallTarget)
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
