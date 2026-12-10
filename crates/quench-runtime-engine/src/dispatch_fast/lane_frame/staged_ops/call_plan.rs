//! The call plans of the call rows over a `LaneFrame`: a getter's entry, a direct call's plan (`direct_plan`), and
//! the admission of a call site's cached target (`cached_target`, `proved_form`, `admits_call`, `relink_callee`).

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The plan of `call`'s call to `target`, its `this` bound as `direct_call_this_in_lane` binds it: lexical
/// (and plain) as the bound `this`, sloppy through `bind_this` with the global object, else as it is.
#[inline(always)]
pub(super) fn direct_plan(
    call: &LaneCall,
    target: &ScriptCallTarget,
    identity: quench_runtime::staged::Identity,
) -> quench_runtime::staged::CallEntry {
    let lexical = || {
        Some(quench_runtime::staged::plan::Bound {
            this: target.lexical_this.to_bits(),
            arguments: quench_runtime::staged::plan::WordList { start: 0, count: 0 },
        })
    };
    let (sloppy, bound) = if call.form.plain {
        // A plain call's receiver is `undefined` by its record, whose `this` is its target's.
        (None, lexical())
    } else {
        match target.this_binding() {
            ThisBinding::Lexical => (None, lexical()),
            // SAFETY: the realm's global object, read only for a sloppy callee.
            ThisBinding::Sloppy => (Some(unsafe { *call.globals }.to_bits()), None),
            _ => (None, None),
        }
    };
    quench_runtime::staged::CallEntry::Direct(quench_runtime::staged::DirectPlan {
        kind: quench_runtime::staged::CalleeKind::Script,
        identity,
        sloppy,
        registers: target.registers,
        returned: 0,
        bound,
    })
}

/// The plan of a frame call of `callee` (`CallForm::frame`): the callee as the row read it and the receiver as
/// it is, which the frame its activation pushes binds (`frame_call_activation`); no lane entry, so no registers.
#[inline]
pub(super) fn frame_plan(callee: Value) -> quench_runtime::staged::CallEntry {
    quench_runtime::staged::CallEntry::Direct(quench_runtime::staged::DirectPlan {
        kind: quench_runtime::staged::CalleeKind::Script,
        identity: quench_runtime::staged::Identity::Folded(callee.to_bits()),
        sloppy: None,
        registers: 0,
        returned: 0,
        bound: None,
    })
}

/// A getter's entry (`getters::invoke_getter`), a plain call where it is one: a read that writes its register,
/// no `with` scope, an entry that activates its registers alone, of the running program; else `Helper`.
#[inline(always)]
pub(super) fn getter_entry(
    call: &LaneCall,
    site: &quench_runtime::staged::Invocation,
) -> quench_runtime::staged::CallEntry {
    let cx = call.context.cast::<LaneContext>();
    // SAFETY: the running lane's context; `target` is the entry the read resolved, which outlives the call.
    let (vm, target) = unsafe { (vm(cx), &*call.target.get()) };
    let returns = unsafe { (*call.record).a } & quench_runtime::bytecode::RETURN_REGISTER != 0;
    if site.returns
        || returns
        || vm.scope.with_entered
        || !target.entry.activates()
        || target.forwards()
        || target.settles()
        || target.program() != unsafe { (*cx).program }
    {
        return quench_runtime::staged::CallEntry::Helper;
    }
    direct_plan(
        call,
        target,
        quench_runtime::staged::Identity::Guarded(target.callee.to_bits()),
    )
}

/// The entry of `callee` in the running lane's script call cache, for a site meeting another callee than its link names
/// (a polymorphic `this.task.run(p)`): the callee's own entry in its set's two ways (`Vm::script_call_index`), which the
/// call record's link names from then on. `None` where no way holds the callee.
#[cold]
#[inline(never)]
pub(super) fn relink_callee<'a>(
    record: *const LaneInstruction,
    stack: &'a LaneStack,
    callee: Value,
) -> Option<&'a ScriptCallTarget> {
    let entries = &stack.resolved.script_targets.entries;
    let set = stack.resolved.script_targets.set(callee)?;
    let (way, entry) = [set, set | 1].into_iter().find_map(|way| {
        entries
            .get(way)
            .filter(|entry| entry.callee == callee)
            .map(|entry| (way, entry))
    })?;
    // SAFETY: the call record the row runs; the entry count stays below `PLAIN_LINK` (`SCRIPT_CALL_TARGETS`).
    unsafe {
        (*record)
            .call_link
            .set(way as u16 | crate::dispatch_fast::PLAIN_LINK)
    };
    Some(entry)
}

/// Whether the admitted `target` serves the call `call` makes with `count` arguments: its admission is the lane's, its
/// parameters take the argument count (`call::concrete_fits`), and a leaf form names its leaf.
#[inline(always)]
pub(super) fn admits_call(
    call: &LaneCall,
    stack: &LaneStack,
    target: &ScriptCallTarget,
    count: u16,
) -> bool {
    if target.admission != stack.admission {
        return false;
    }
    // A static count is the row's (`call_form`), so its tests fold as `script_call_prove_miss`'s `ARGC`.
    let argc = if call.form.argc == ANY_ARGC {
        count
    } else {
        call.form.argc
    };
    let leaf = call.form.leaf;
    // The target's entry is its leaf's form (a leaf call), or a plain call's count is within its copies.
    if (leaf == NOT_LEAF && argc > FIXED_ARGUMENT_COPIES)
        || (leaf != NOT_LEAF && target.entry != CallEntry::leaf(leaf))
        || !quench_runtime::staged::call::concrete_fits(u64::from(target.params), u64::from(argc))
    {
        return false;
    }
    debug_assert!(
        leaf != NOT_LEAF || target.entry.activates(),
        "a proved plain call's entry activates"
    );
    true
}

/// The callee register and the argument count of a call site the proved calls make (`call_entry`): a callee and a
/// receiver register and a window, whose returning form the call's `returns` matches, and which does not forward. A
/// returning call is admitted by its form alone (`CallForm::returns`, which `specialize_script_calls` sets where
/// `returning_call_admitted` holds for the function); a forwarding call is never.
#[inline(always)]
pub(super) fn proved_form(
    call: &LaneCall,
    site: &quench_runtime::staged::Invocation,
) -> Option<(quench_runtime::bytecode::Register, u16)> {
    use quench_runtime::staged::{Arguments, Callee, Receiver};
    let (Callee::Register(callee_register), Receiver::Register(_), Arguments::Window { count, .. }) =
        (site.callee, site.receiver, site.arguments)
    else {
        return None;
    };
    (site.returns == call.form.returns && !site.forwards).then_some((callee_register, count))
}

/// The cache entry a call site admits for `callee` (`call_entry`): the entry its link names where that entry holds
/// `callee`, else the callee's own entry in the cache (`relink_callee`). `None` where the cache holds no entry of it.
#[inline(always)]
pub(super) fn cached_target<'a>(
    call: &LaneCall,
    stack: &'a LaneStack,
    callee: Value,
) -> Option<&'a ScriptCallTarget> {
    let entries = &stack.resolved.script_targets.entries;
    // SAFETY: the call record the row runs.
    let index = usize::from(unsafe { (*call.record).call_link.get() }) & (entries.len() - 1);
    // SAFETY: the cache's length is a power of two (`SCRIPT_CALL_TARGETS_INITIAL`), so the masked
    // index lies within it; nothing before the hand-off resolves a target or collects.
    let linked = unsafe { entries.get_unchecked(index) };
    if linked.callee == callee {
        Some(linked)
    } else {
        relink_callee(call.record, stack, callee)
    }
}
