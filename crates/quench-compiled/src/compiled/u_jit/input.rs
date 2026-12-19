//! Synchronous loop snapshot and admission for online `u-jit` (`Depth::Full`) compilation.

mod facts;
mod sites;

use facts::analyze_loop_facts;
pub(super) use facts::{AnalysisFacts, analyze_text_facts};
pub use sites::{FieldReadEntry, FieldReadSnap, FieldStoreSnap, GlobalSnap, MathSite, ProtoConst};
pub(super) use sites::{BuildCtx, SiteInputs, SnapshotCollector};
use sites::classify_instructions;

use super::super::facts::immediate;
use super::super::lane_interface::OperandKinds;
use super::super::lane_methods::OperandKindsOps1;
use super::super::lane_types::OperandClass;
use super::super::native_dump_directory;
use super::super::osr_compile::base_pending::loop_fields;
use super::super::osr_compile::loop_shapes::{loop_shapes, stored_after_reads};
use super::super::osr_compile::{LoopCompile, OsrFacts};
use super::super::region_facts::StableFacts;
use super::super::{Crossing, ElementViews, Refusal};
use quench_edge::ShapeId;
use quench_rows::Dep;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{
    Atom, MethodSite, Register, ResidualProgram, WideInstruction, for_each_instruction_successor,
};
use quench_runtime::compile::liveness::{ROOT_MAP_REGISTERS, RegisterSet, register_in};
use quench_runtime::folded_roots::FoldedRoots;
use quench_runtime::staged::{Constant, DecodeContext};
use quench_runtime::tier_surface::TypedArrayKind;
use quench_runtime::typed_ir::Type;
use quench_runtime::value::Value;
use quench_runtime::vm::tier_policy::LANE_BODY_MAX_CODE_BYTES;

/// Binary search helper for sorted dense-key association tables.
pub fn lookup_sorted<K: Ord, V>(entries: &[(K, V)], key: K) -> Option<&V> {
    let idx = entries.binary_search_by(|(k, _)| k.cmp(&key)).ok()?;
    Some(&entries[idx].1)
}

pub(super) fn insert_sorted<K: Ord, V>(entries: &mut Vec<(K, V)>, key: K, value: V) {
    match entries.binary_search_by(|(k, _)| k.cmp(&key)) {
        Ok(idx) => entries[idx].1 = value,
        Err(idx) => entries.insert(idx, (key, value)),
    }
}

/// Decodes a `u-jit` instruction, returning whether it completes via `RowCompletion::Return`.
pub(super) fn decode_ujit_op<W, P, F: FnMut() -> P>(
    insn: WideInstruction,
    ctx: DecodeContext<'_>,
    proofs: (F, P),
) -> Option<(quench_runtime::staged::Operation<W, P>, bool)> {
    use quench_runtime::staged::Operation;
    if let Some(op) = Operation::decode_projected(insn, ctx, proofs, false) {
        return Some((op, false));
    }
    let (op, quench_runtime::bytecode::RowCompletion::Return) =
        Operation::decode_completed(insn, ctx)?
    else {
        return None;
    };
    Some((op, true))
}

/// Whether a `u-jit` snapshot represents an OSR loop region or a whole function body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitKind {
    Loop,
    Body {
        function_id: u32,
        params: u16,
        has_loops: bool,
    },
}

/// Owned, `Send`-safe snapshot compiled on a background thread.
pub struct LoopSnapshot {
    pub unit_kind: UnitKind,
    pub inline: Option<super::inline::InlineMeta>,
    pub header: u32,
    pub backedge: u32,
    pub register_count: u16,
    pub instructions: Box<[WideInstruction]>,
    pub constants: Box<[(u32, Value)]>,
    pub method_sites: Box<[MethodSite]>,
    pub live_in_loop: Box<[Option<RegisterSet>]>,
    pub live_out: Box<[(u32, RegisterSet)]>,
    pub entry_types: Box<[Type]>,
    pub widened: BitSet,
    pub typed_rows: Box<[Option<TypedArrayKind>]>,
    pub field_reads: Box<[(u16, FieldReadSnap)]>,
    pub field_stores: Box<[(u16, FieldStoreSnap)]>,
    pub globals: Box<[(u32, GlobalSnap)]>,
    pub math_calls: Box<[(u32, MathSite)]>,
    pub element_views: ElementViews,
    pub invariant_shapes: Box<[(Register, ShapeId)]>,
    pub this_shape: Option<ShapeId>,
    pub realm_proof: Option<(u64, i32)>,
    pub crossing: Crossing,
    pub uses_captures: bool,
    pub uses_this: bool,
    pub admitted: BitSet,
    pub no_overflow: BitSet,
    pub no_neg_zero: BitSet,
    pub non_negative_index: BitSet,
    pub within_bounds: BitSet,
    pub stable: StableFacts,
    pub roots: FoldedRoots,
    pub dump_clif: bool,
    pub max_code_bytes: usize,
    pub param_regs: Box<[u16]>,
    pub direct_calls: Box<[(usize, super::calls::DirectCallSite)]>,
}

impl LoopSnapshot {
    pub fn constant_value(&self, index: usize) -> Option<Value> {
        crate::compiled::osr_loop::lookup_sparse_constant(&self.constants, index)
            .filter(|&value| value != Value::DELETED)
    }

    pub fn is_body(&self) -> bool {
        matches!(self.unit_kind, UnitKind::Body { .. })
    }

    pub fn has_loops(&self) -> bool {
        !matches!(self.unit_kind, UnitKind::Body { has_loops: false, .. })
    }

    pub fn can_fast_entry(&self) -> bool {
        matches!(
            self.unit_kind,
            UnitKind::Body { params, .. }
                if usize::from(params) <= super::calls::MAX_FAST_PARAMS
                    && self.param_regs.len() == usize::from(params)
        )
    }

    pub fn caller_register_count(&self) -> u16 {
        self.inline
            .as_ref()
            .map_or(self.register_count, |m| m.caller_registers)
    }

    pub fn constant_at(&self, index: usize) -> Option<Constant> {
        self.constant_value(index).map(Constant::untyped)
    }

    pub fn is_live_at(&self, pc: u32, register: u16) -> bool {
        if let Some(inline) = &self.inline
            && pc == self.header
            && register >= inline.caller_registers
        {
            return false;
        }
        let idx = usize::from(register);
        if register >= ROOT_MAP_REGISTERS {
            return true;
        }
        let mask = if pc >= self.header && pc <= self.backedge {
            self.live_in_loop.get((pc - self.header) as usize).copied().flatten()
        } else {
            lookup_sorted(&self.live_out, pc).copied()
        };
        mask.is_none_or(|set| register_in(set, idx))
    }
}

pub(super) fn decode_value_constant(constants: &[Value], index: usize) -> Option<Constant> {
    let value = *constants.get(index)?;
    (value != Value::DELETED).then(|| Constant::untyped(value))
}

pub(super) struct SnapSites {
    pub field_reads: Vec<(u16, FieldReadSnap)>,
    pub field_stores: Vec<(u16, FieldStoreSnap)>,
    pub globals: Vec<(u32, GlobalSnap)>,
    pub math_calls: Vec<(u32, MathSite)>,
}

/// Decodes and admits the loop region synchronously on the VM thread.
pub fn admit_and_snapshot(
    input: &LoopCompile<'_>,
) -> Result<(LoopSnapshot, Crossing, OsrFacts, FoldedRoots, StableFacts), Refusal> {
    if input.region.inlining.is_some()
        || input.region.stencil_only
        || input.region.instructions.is_empty()
    {
        return Err(Refusal::NoTier);
    }
    let function = input.program.function(input.function_id as usize);
    let mut field_table = loop_fields(input.region, input.observation);
    stored_after_reads(&input.region.instructions, &mut field_table);
    let native_at = |pc: usize| input.calls.callees.native(pc);
    let site_inputs = SiteInputs {
        program: input.program,
        function_id: input.function_id,
        header: input.region.header,
        instructions: &input.region.instructions,
        stores: input.stores,
        reads: input.reads,
        globals: input.globals.as_ref(),
        store_loads: &input.observation.store_loads,
        native_at: &native_at,
        stored_captures: &input.region.stored_captures,
    };
    let (admitted, sites, collect) = run_classification(&site_inputs, &field_table);
    if !has_admitted_cycle(&input.region.instructions, input.region.header, &admitted) {
        return Err(Refusal::NoTier);
    }
    let constants = crate::compiled::osr_loop::collect_sparse_constants(
        &input.region.instructions,
        &input.program.constants,
        immediate,
    );
    let (shapes, collect) = collect_invariant_shapes(input, collect);
    let analysis = analyze_loop_facts(input, &admitted);
    Ok(finalize_snapshot(input, function.registers, constants, admitted, sites, shapes, collect, analysis))
}

pub(super) fn run_classification(
    input: &SiteInputs<'_>,
    field_table: &[Option<Vec<std::rc::Rc<super::super::NativeFieldLoad>>>],
) -> (BitSet, SnapSites, SnapshotCollector) {
    let mut collect = SnapshotCollector::new();
    let length_atom = find_length_atom(input.program);
    let mut ctx = BuildCtx {
        input,
        field_table,
        length_atom,
        field_reads: Vec::new(),
        field_stores: Vec::new(),
        globals: Vec::new(),
        math_calls: Vec::new(),
        collect: &mut collect,
    };
    let admitted = classify_instructions(&mut ctx);
    let sites = SnapSites {
        field_reads: ctx.field_reads,
        field_stores: ctx.field_stores,
        globals: ctx.globals,
        math_calls: ctx.math_calls,
    };
    (admitted, sites, collect)
}

fn collect_invariant_shapes(
    input: &LoopCompile<'_>,
    mut collect: SnapshotCollector,
) -> (Vec<(Register, ShapeId)>, SnapshotCollector) {
    let shapes: Vec<(Register, ShapeId)> = loop_shapes(input.region, input.observation)
        .into_iter()
        .map(|s| (s.register, s.shape))
        .collect();
    if !shapes.is_empty() {
        collect.uses_heap = true;
    }
    (shapes, collect)
}

pub(super) fn find_length_atom(program: &ResidualProgram) -> Option<Atom> {
    (0..program.atoms.len())
        .find(|&idx| &program.atoms[idx] == "length")
        .map(|idx| Atom::from_raw(idx as u32))
}

pub(super) fn snapshot_constants(program: &ResidualProgram) -> Box<[Value]> {
    program
        .constants
        .iter()
        .map(|c| immediate(c).unwrap_or(Value::DELETED))
        .collect()
}
fn compute_widened(input: &LoopCompile<'_>) -> BitSet {
    compute_widened_specs(&input.observation.operand_specializations)
}

pub(super) fn compute_widened_specs(
    specs: &[quench_rows::specialization::Specialization],
) -> BitSet {
    let mut bits = BitSet::new(specs.len());
    for (idx, spec) in specs.iter().enumerate() {
        let wide = OperandKinds::of_specialization(spec).is_some_and(|kinds| {
            !matches!(kinds.class(), OperandClass::Unseen | OperandClass::Int32)
        });
        if wide {
            bits.insert(idx);
        }
    }
    bits
}

pub(super) fn has_admitted_cycle(
    instructions: &[WideInstruction],
    header: u32,
    admitted: &BitSet,
) -> bool {
    let last = instructions.len().saturating_sub(1);
    let mut seen = BitSet::new(instructions.len());
    let mut stack = vec![0usize];
    while let Some(offset) = stack.pop() {
        if !admitted.contains(offset) || !seen.insert(offset) {
            continue;
        }
        let pc = header as usize + offset;
        let mut reaches_header = false;
        for_each_instruction_successor(pc, instructions[offset], |succ| {
            reaches_header |= offset == last && succ == header as usize;
            if let Some(next) = succ.checked_sub(header as usize)
                && next < instructions.len()
                && !seen.contains(next)
            {
                stack.push(next);
            }
        });
        if reaches_header {
            return true;
        }
    }
    false
}

fn collect_live_out(
    input: &LoopCompile<'_>,
) -> (Box<[Option<RegisterSet>]>, Box<[(u32, RegisterSet)]>) {
    let header = input.region.header;
    let insns = &input.region.instructions;
    let live = input.region.live.as_ref();
    let in_loop = (0..insns.len())
        .map(|off| live.and_then(|m| m.get(header as usize + off)))
        .collect();
    let mut live_out = Vec::new();
    if let Some(masks) = live {
        for (off, &insn) in insns.iter().enumerate() {
            for_each_instruction_successor(header as usize + off, insn, |succ| {
                let target = succ as u32;
                if (target < header || target > input.region.backedge)
                    && let Some(set) = masks.get(succ)
                {
                    insert_sorted(&mut live_out, target, set);
                }
            });
        }
    }
    (in_loop, live_out.into_boxed_slice())
}

pub(super) fn compute_crossing(collect: &SnapshotCollector) -> Crossing {
    if !collect.uses_heap
        && !collect.uses_captures
        && !collect.uses_this
        && collect.realm_proof.is_none()
    {
        Crossing::Bare
    } else {
        Crossing::General
    }
}

pub(super) fn settle_dependencies(
    mut collect: SnapshotCollector,
) -> (Vec<ShapeId>, Vec<Dep>, Vec<Dep>, FoldedRoots, StableFacts) {
    collect.shape_deps.sort_unstable();
    collect.shape_deps.dedup();
    collect.departure_deps.sort_unstable();
    collect.departure_deps.dedup();
    collect.slot_deps.sort_unstable_by_key(|d| (d.shape, d.slot));
    collect.slot_deps.dedup();
    collect.field_cache_deps.sort_unstable();
    collect.field_cache_deps.dedup();
    collect.holders.sort_unstable();
    collect.holders.dedup();
    collect.chains.sort_unstable();
    collect.chains.dedup();
    collect.global_facts.sort_unstable();
    collect.global_facts.dedup();
    let roots = collect.roots.settled();
    let stable = StableFacts {
        holders: collect.holders.into_boxed_slice(),
        chains: collect.chains.into_boxed_slice(),
        globals: collect.global_facts.into_boxed_slice(),
        roots: roots.clone(),
        slots: collect.slot_deps.into_boxed_slice(),
        ..StableFacts::default()
    };
    (collect.shape_deps, collect.departure_deps, collect.field_cache_deps, roots, stable)
}

struct SnapMeta {
    register_count: u16,
    constants: Box<[(u32, Value)]>,
    admitted: BitSet,
    sites: SnapSites,
    invariant_shapes: Vec<(Register, ShapeId)>,
    crossing: Crossing,
    realm_proof: Option<(u64, i32)>,
    uses_captures: bool,
    uses_this: bool,
    analysis: AnalysisFacts,
    stable: StableFacts,
    roots: FoldedRoots,
}

#[allow(clippy::too_many_arguments)]
fn finalize_snapshot(
    input: &LoopCompile<'_>,
    register_count: u16,
    constants: Box<[(u32, Value)]>,
    admitted: BitSet,
    sites: SnapSites,
    invariant_shapes: Vec<(Register, ShapeId)>,
    collect: SnapshotCollector,
    analysis: AnalysisFacts,
) -> (LoopSnapshot, Crossing, OsrFacts, FoldedRoots, StableFacts) {
    let crossing = compute_crossing(&collect);
    let realm_proof = collect.realm_proof;
    let uses_captures = collect.uses_captures;
    let uses_this = collect.uses_this;
    let (shape_deps, dep_deps, _field_caches, roots, stable) = settle_dependencies(collect);
    let facts = OsrFacts {
        local_views: Box::default(),
        shape_dependencies: shape_deps,
        departure_shapes: dep_deps,
        slot_dependencies: stable.slots.to_vec(),
        roots: roots.clone(),
        stable: stable.clone(),
        calls: super::super::lane_compile::LaneDependencies::default(),
    };
    let meta = SnapMeta {
        register_count, constants, admitted, sites, invariant_shapes, crossing,
        realm_proof, uses_captures, uses_this, analysis, stable: stable.clone(), roots: roots.clone(),
    };
    let snapshot = build_loop_snapshot(input, meta);
    (snapshot, crossing, facts, roots, stable)
}

fn build_loop_snapshot(input: &LoopCompile<'_>, meta: SnapMeta) -> LoopSnapshot {
    let (live_in_loop, live_out) = collect_live_out(input);
    let method_sites = DecodeContext::of(input.program).method_sites.to_vec().into_boxed_slice();
    LoopSnapshot {
        unit_kind: UnitKind::Loop,
        inline: None,
        header: input.region.header,
        backedge: input.region.backedge,
        register_count: meta.register_count,
        instructions: input.region.instructions.clone().into_boxed_slice(),
        constants: meta.constants,
        method_sites,
        live_in_loop,
        live_out,
        entry_types: input.observation.entry_types.clone().into_boxed_slice(),
        widened: compute_widened(input),
        typed_rows: input.observation.typed_rows.clone().into_boxed_slice(),
        field_reads: meta.sites.field_reads.into_boxed_slice(),
        field_stores: meta.sites.field_stores.into_boxed_slice(),
        globals: meta.sites.globals.into_boxed_slice(),
        math_calls: meta.sites.math_calls.into_boxed_slice(),
        element_views: input.views.unwrap_or_default(),
        invariant_shapes: meta.invariant_shapes.into_boxed_slice(),
        this_shape: None,
        realm_proof: meta.realm_proof,
        crossing: meta.crossing,
        uses_captures: meta.uses_captures,
        uses_this: meta.uses_this,
        admitted: meta.admitted,
        no_overflow: meta.analysis.no_overflow,
        no_neg_zero: meta.analysis.no_neg_zero,
        non_negative_index: meta.analysis.non_negative_index,
        within_bounds: meta.analysis.within_bounds,
        stable: meta.stable,
        roots: meta.roots,
        dump_clif: native_dump_directory().is_some(),
        max_code_bytes: LANE_BODY_MAX_CODE_BYTES,
        param_regs: Box::default(),
        direct_calls: Box::default(),
    }
}
