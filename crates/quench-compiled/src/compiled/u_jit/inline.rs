//! Multi-level monomorphic inlining (`Call`, `CallMethod`, `CallThisMethod`) for whole-function `u-jit`.

mod markers;
mod plan;
mod splice;

pub(super) use markers::{emit_inlined_return, emit_marker_guard};

use std::rc::Rc;

use quench_edge::ShapeId;
use quench_runtime::bytecode::{Function, Register, ResidualProgram, WideInstruction};
use quench_runtime::compile::liveness::RegisterSet;
use quench_runtime::value::Value;
use quench_runtime::vm::Vm;
use quench_runtime::vm::engine_types::InlinedCall;

use crate::compiled::NativeFieldLoad;
use crate::compiled::lane_unit::Origin;

use super::input::{FieldReadEntry, SnapshotCollector, lookup_sorted};

pub const INLINED_RECEIVER_THIS: u16 = u16::MAX;
pub const INLINED_RECEIVER_UNDEFINED: u16 = u16::MAX - 1;

const MAX_INLINE_DEPTH: usize = 5;
const MAX_CALLEE_INSNS: usize = 96;
const MAX_UNIT_INSNS: usize = 512;
const MAX_UNIT_REGS: u16 = 256;

#[derive(Clone, Copy)]
pub enum InlinedReceiver {
    Reg(Register),
    ParentThis,
    Undefined,
}

#[derive(Clone)]
pub enum GuardKind {
    Identity {
        callee_reg: Register,
        expected_callee: u64,
    },
    MethodInherited {
        shape: ShapeId,
        holder: ShapeId,
        link: u32,
        expected_callee: u64,
    },
    MethodOwn {
        entry: FieldReadEntry,
        expected_callee: u64,
    },
}

#[derive(Clone)]
pub struct CallSiteGuard {
    pub frame: usize,
    pub guard: GuardKind,
    pub receiver: InlinedReceiver,
    pub args: Box<[(Register, Option<Register>)]>,
}

#[derive(Clone, Copy)]
pub struct InlinedReturn {
    pub result: Option<Register>,
    pub return_pc: Option<u32>,
    pub continuation: usize,
}

pub struct InlineMeta {
    pub frames: Box<[InlinedCall]>,
    pub origins: Box<[Origin]>,
    pub caller_len: u32,
    pub caller_registers: u16,
    pub caller_live: Box<[Option<RegisterSet>]>,
    pub frame_live: Box<[Box<[Option<RegisterSet>]>]>,
    pub markers: Box<[(usize, CallSiteGuard)]>,
    pub returns: Box<[(usize, InlinedReturn)]>,
}

impl InlineMeta {
    pub fn origin(&self, off: usize) -> Origin {
        self.origins
            .get(off)
            .copied()
            .unwrap_or(Origin::Caller(self.caller_len))
    }

    pub fn marker(&self, off: usize) -> Option<&CallSiteGuard> {
        lookup_sorted(&self.markers, off)
    }

    pub fn inlined_return(&self, off: usize) -> Option<InlinedReturn> {
        lookup_sorted(&self.returns, off).copied()
    }
}

pub(super) struct InlinedSpan {
    pub function_id: u32,
    pub caller_len: usize,
}

pub(super) struct InlinedUnit {
    pub instructions: Vec<WideInstruction>,
    pub origin_map: Vec<(u32, u32)>,
    pub unit_registers: u16,
    pub caller_registers: u16,
    pub spans: Vec<InlinedSpan>,
    pub meta: Option<InlineMeta>,
    pub deps_loads: Vec<Rc<NativeFieldLoad>>,
    pub holders: Vec<u32>,
    pub chains: Vec<quench_runtime::code_dependencies::PrototypeChain>,
    pub roots: Vec<Value>,
}

pub(super) fn build_inlined_unit(
    vm: &Vm,
    program: &ResidualProgram,
    function_id: u32,
    body: &Function,
    constants: &[Value],
) -> InlinedUnit {
    splice::build_unit(vm, program, function_id, body, constants)
}

pub(super) fn fold_inline_deps(unit: &InlinedUnit, collect: &mut SnapshotCollector) {
    for load in &unit.deps_loads {
        collect.note_field_load(load);
    }
    collect.holders.extend_from_slice(&unit.holders);
    collect.chains.extend_from_slice(&unit.chains);
    for &root in &unit.roots {
        collect.roots.embed_heap_identity(root);
    }
}
