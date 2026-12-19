//! Register-ABI direct and self-recursive call discovery and types for `u-jit` bodies.

pub mod emit;

use quench_edge::ShapeId;
use quench_runtime::Value;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{Function, Register, ResidualProgram, WideInstruction};
use quench_runtime::staged::{CallOperation, Callee, DecodeContext, Invocation, Operation, Receiver};
use quench_runtime::vm::Vm;
use quench_runtime::vm::engine_types::{DirectCallee, NativeFieldLoad};

use super::inline::InlinedUnit;
use super::input::{FieldReadEntry, SnapshotCollector, decode_value_constant};
use crate::compiled::DirectCandidates;
use crate::compiled::direct_callee::DirectCalleeOps1;
use crate::compiled::object_slots::{InheritedConstantOps1, NativeFieldLoadOps1};

/// Maximum guest parameter count passed directly in registers in `fast_entry` calls.
pub const MAX_FAST_PARAMS: usize = 6;

/// How the receiver (`this`) argument of a direct `fast_entry` call is sourced.
#[derive(Clone, Copy, Debug)]
pub enum DirectCallReceiver {
    Undefined,
    This,
    Register(Register),
    Global(u64),
}

/// Guard proving the callee identity before dispatching a direct `fast_entry` call.
#[derive(Clone)]
pub enum DirectCallGuard {
    Known,
    Identity {
        reg: Register,
        expected_callee: u64,
    },
    MethodInherited {
        receiver: Option<Register>,
        shape: ShapeId,
        holder: ShapeId,
        link: u32,
        expected_callee: u64,
    },
    MethodOwn {
        receiver: Option<Register>,
        entry: FieldReadEntry,
        expected_callee: u64,
    },
}

/// Direct call target specialization kind.
#[derive(Clone, Copy, Debug)]
pub enum DirectCallTarget {
    SelfRecursive {
        params: u16,
        capture_word: u64,
    },
    CrossFunction {
        params: u16,
        entry_cell: usize,
        capture_word: u64,
    },
}

impl DirectCallTarget {
    pub fn params(self) -> u16 {
        match self {
            Self::SelfRecursive { params, .. } | Self::CrossFunction { params, .. } => params,
        }
    }
}

/// One admitted root-origin direct or self-recursive call inside a `u-jit` body.
#[derive(Clone)]
pub struct DirectCallSite {
    pub unit_off: usize,
    pub caller_pc: u32,
    pub target: DirectCallTarget,
    pub guard: DirectCallGuard,
    pub callee_bits: u64,
    pub receiver: DirectCallReceiver,
    pub args: Box<[Register]>,
    pub result: Register,
    pub returns: bool,
}

/// Inputs for `discover_direct_calls`, grouped to stay within small arity limits.
pub(super) struct DiscoverInputs<'a> {
    pub program: &'a ResidualProgram,
    pub function: u32,
    pub inlined: &'a InlinedUnit,
    pub constants: &'a [Value],
    pub direct_candidates: &'a [DirectCandidates],
    pub self_fast_ok: bool,
    pub self_uses_captures: bool,
}

/// Discovers monomorphic root-level direct/self-recursive calls not yet admitted (or inlined),
/// marks them admitted, records dependencies on `collect`, and returns the admitted sites.
pub(super) fn discover_direct_calls(
    vm: &Vm,
    input: &DiscoverInputs<'_>,
    admitted: &mut BitSet,
    collect: &mut SnapshotCollector,
) -> Box<[(usize, DirectCallSite)]> {
    if !input.self_fast_ok {
        return Box::default();
    }
    let mut sites = Vec::new();
    let method_sites = DecodeContext::of(input.program).method_sites;
    let constant_at = |idx: usize| decode_value_constant(input.constants, idx);
    let ctx = DecodeContext { constants: &[], constant_at: Some(&constant_at), method_sites };
    for (off, &insn) in input.inlined.instructions.iter().enumerate() {
        if admitted.contains(off) {
            continue;
        }
        let Some(&(fn_id, orig_pc)) = input.inlined.origin_map.get(off) else {
            continue;
        };
        if fn_id != input.function {
            continue;
        }
        if let Some(site) = try_admit_call(vm, input, ctx, (off, orig_pc, insn), collect) {
            admitted.insert(off);
            sites.push((off, site));
        }
    }
    sites.sort_unstable_by_key(|(off, _)| *off);
    sites.into_boxed_slice()
}

fn try_admit_call(
    vm: &Vm,
    input: &DiscoverInputs<'_>,
    ctx: DecodeContext<'_>,
    (off, orig_pc, insn): (usize, u32, WideInstruction),
    collect: &mut SnapshotCollector,
) -> Option<DirectCallSite> {
    if insn.direct_eval() || insn.parameter_eval() {
        return None;
    }
    let Operation::Call(CallOperation::Site(inv)) =
        Operation::<u64, ()>::decode_projected(insn, ctx, (|| (), ()), false)?
    else {
        return None;
    };
    if inv.forwards {
        return None;
    }
    let [dc] = input.direct_candidates.get(orig_pc as usize)?.as_slice() else {
        return None;
    };
    if dc.forwarder.is_some()
        || usize::from(dc.target.params) > MAX_FAST_PARAMS
        || inv.arguments.count() != dc.target.params
    {
        return None;
    }
    let callee_fn = input.program.function_get(dc.target.function as usize)?;
    let receiver = resolve_receiver(&inv, dc, callee_fn, collect)?;
    let args: Box<[Register]> = inv
        .arguments
        .registers(&input.program.method_arguments)
        .collect();
    if args.len() != usize::from(dc.target.params) {
        return None;
    }
    let (guard, method_load) = resolve_guard(vm, input.program, &inv, dc)?;
    let target = resolve_target(input, dc, callee_fn, &guard)?;
    record_call_deps(dc, &guard, method_load.as_ref(), collect);
    Some(DirectCallSite {
        unit_off: off,
        caller_pc: orig_pc,
        target,
        guard,
        callee_bits: dc.callee.to_bits(),
        receiver,
        args,
        result: inv.result,
        returns: inv.returns,
    })
}

fn resolve_receiver(
    inv: &Invocation,
    dc: &DirectCallee,
    callee_fn: &Function,
    collect: &mut SnapshotCollector,
) -> Option<DirectCallReceiver> {
    if dc.lexical {
        return None;
    }
    match inv.receiver {
        Receiver::Undefined => match dc.sloppy {
            Some(globals) => {
                collect.roots.embed_heap_identity(globals);
                Some(DirectCallReceiver::Global(globals.to_bits()))
            }
            None => Some(DirectCallReceiver::Undefined),
        },
        Receiver::Register(reg) if sloppy_receiver_ok(dc, callee_fn, &inv.callee) => {
            Some(DirectCallReceiver::Register(reg))
        }
        Receiver::This { path: None } if sloppy_receiver_ok(dc, callee_fn, &inv.callee) => {
            Some(DirectCallReceiver::This)
        }
        _ => None,
    }
}

fn sloppy_receiver_ok(dc: &DirectCallee, callee_fn: &Function, callee: &Callee) -> bool {
    dc.sloppy.is_none()
        || matches!(callee, Callee::Method { .. })
        || !fn_uses_this(callee_fn)
}

fn fn_uses_this(func: &Function) -> bool {
    func.instructions().any(|insn| {
        matches!(
            Operation::<u64, ()>::of(insn),
            Some(
                Operation::LoadThis { .. }
                    | Operation::GetField { base: quench_runtime::bytecode::FieldBase::THIS, .. }
                    | Operation::SetField { base: None, .. }
            )
        )
    })
}

fn fn_uses_captures(func: &Function) -> bool {
    func.instructions()
        .any(|insn| matches!(Operation::<u64, ()>::of(insn), Some(Operation::LoadCapture { .. })))
}

fn resolve_guard(
    vm: &Vm,
    program: &ResidualProgram,
    inv: &Invocation,
    dc: &DirectCallee,
) -> Option<(DirectCallGuard, Option<NativeFieldLoad>)> {
    match inv.callee {
        Callee::Known(fn_id) => {
            (u32::from(fn_id) == dc.target.function).then_some((DirectCallGuard::Known, None))
        }
        Callee::Register(reg) => Some((
            DirectCallGuard::Identity { reg, expected_callee: dc.callee.to_bits() },
            None,
        )),
        Callee::Method { site: ms_idx, .. } => {
            let receiver = match inv.receiver {
                Receiver::Register(reg) => Some(reg),
                Receiver::This { path: None } => None,
                _ => return None,
            };
            resolve_method_guard(vm, program, ms_idx, receiver, dc)
        }
    }
}

fn resolve_method_guard(
    vm: &Vm,
    program: &ResidualProgram,
    ms_idx: u32,
    receiver: Option<Register>,
    dc: &DirectCallee,
) -> Option<(DirectCallGuard, Option<NativeFieldLoad>)> {
    let ms = DecodeContext::of(program).method_sites.get(ms_idx as usize)?;
    let [load] = vm.native_field_read_descriptors(ms.cache_site).try_into().ok()?;
    if load.function_shape || load.guessed() || load.absent {
        return None;
    }
    let shape = load.shape()?;
    if let Some(holder) = load.holder {
        let &[(link, callee_val)] = load.inherited?.values() else {
            return None;
        };
        if callee_val.to_bits() != dc.callee.to_bits() {
            return None;
        }
        return Some((
            DirectCallGuard::MethodInherited {
                receiver,
                shape,
                holder: ShapeId::from_raw(holder),
                link,
                expected_callee: callee_val.to_bits(),
            },
            Some(load),
        ));
    }
    let entry = FieldReadEntry {
        shape,
        slot: load.slot,
        storage_len: load.storage_len,
        formed: load.formed,
        ty: load.ty,
    };
    Some((
        DirectCallGuard::MethodOwn { receiver, entry, expected_callee: dc.callee.to_bits() },
        Some(load),
    ))
}

fn resolve_target(
    input: &DiscoverInputs<'_>,
    dc: &DirectCallee,
    callee_fn: &Function,
    guard: &DirectCallGuard,
) -> Option<DirectCallTarget> {
    if dc.target.function == input.function {
        if !input.self_fast_ok {
            return None;
        }
        let capture_word = if input.self_uses_captures { dc.capture_word() } else { 0 };
        if input.self_uses_captures
            && (capture_word == 0 || matches!(guard, DirectCallGuard::Known))
        {
            return None;
        }
        return Some(DirectCallTarget::SelfRecursive {
            params: dc.target.params,
            capture_word,
        });
    }
    let capture_word = dc.capture_word();
    if fn_uses_captures(callee_fn)
        && (capture_word == 0 || matches!(guard, DirectCallGuard::Known))
    {
        return None;
    }
    Some(DirectCallTarget::CrossFunction {
        params: dc.target.params,
        entry_cell: dc.cell,
        capture_word,
    })
}

/// Demands missing `u-jit` bodies for non-inlined direct callee candidates without registering
/// caller invalidation (callers late-bind through `EntryCell::proven_entry`).
pub(super) fn bind_ujit_callees(function: u32, direct_candidates: &[DirectCandidates]) {
    use crate::compiled::lane_interface::lane_view_demand_body;
    for cands in direct_candidates {
        let [dc] = cands.as_slice() else { continue };
        if dc.target.function == function
            || dc.forwarder.is_some()
            || usize::from(dc.target.params) > MAX_FAST_PARAMS
        {
            continue;
        }
        if !dc.body.as_ref().is_none_or(|b| b.rows.is_some() || b.proven.is_none()) {
            continue;
        }
        // SAFETY: a resolved target's view outlives its program.
        if let Some(view) = unsafe { dc.target.view.as_ref() } {
            lane_view_demand_body(view);
        }
    }
}

fn record_call_deps(
    dc: &DirectCallee,
    guard: &DirectCallGuard,
    method_load: Option<&NativeFieldLoad>,
    collect: &mut SnapshotCollector,
) {
    if !matches!(guard, DirectCallGuard::Known) {
        collect.roots.embed_heap_identity(dc.callee);
    }
    if let Some(load) = method_load {
        collect.note_field_load(load);
        if let Some(holder) = load.holder {
            collect.holders.push(holder);
        }
        if let Some(inherited) = load.inherited {
            collect.chains.extend(inherited.chains());
        }
    }
}
