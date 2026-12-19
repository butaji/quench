//! Whole-function `u-jit` compilation and `LaneMethod` publication.

mod remap;

use std::rc::Rc;

use quench_edge::ShapeId;
use quench_rows::call_facts::{Forget, ReturnFact};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{
    Function, ResidualProgram, WideInstruction, for_each_instruction_successor,
};
use quench_runtime::staged::{DecodeContext, Operation};
use quench_runtime::typed_ir::Type;
use quench_runtime::value::Value;
use quench_runtime::vm::Vm;
use quench_runtime::vm::engine_types::{
    BodyCalls, BodyEntry, EntryFacts, ExitTable, InlinedCall, LaneMethod,
};
use quench_runtime::vm::tier_policy::LANE_BODY_MAX_CODE_BYTES;

use crate::compiled::code_heap::CodeMemoryOps1;
use crate::compiled::exit_protocol::ExitTableOps1;
use crate::compiled::lane_compile::{LaneBodyOutcome, LaneDependencies};
use crate::compiled::lane_interface::{LaneView, recovery_space_inlined};
use crate::compiled::lane_sites::CompiledLaneSitesVm;
use crate::compiled::osr_compile::loop_shapes::stored_after_reads;
use crate::compiled::region_facts::{StableFacts, parameter_register};
use crate::compiled::{
    CodeMemory, Crossing, DirectCandidates, DumpSite, ElementViews, code_heap, dump_native_code,
    native_dump_directory,
};

use super::inline::{InlinedUnit, build_inlined_unit, fold_inline_deps};
use super::input::{
    LoopSnapshot, SiteInputs, UnitKind, has_admitted_cycle, run_classification,
    settle_dependencies, snapshot_constants,
};
use super::plan::BOOL_TYPE;

const MAX_UJIT_BODY_INSTRUCTIONS: usize = 512;

struct BodyAdmit {
    admitted: BitSet,
    has_loops: bool,
    element_views: ElementViews,
}

struct BodyFacts {
    sites: super::input::SnapSites,
    realm_proof: Option<(u64, i32)>,
    uses_captures: bool,
    uses_this: bool,
    stable: StableFacts,
    roots: quench_runtime::folded_roots::FoldedRoots,
}

struct PublishMeta {
    function: u32,
    caller_registers: u16,
    addresses_locals: bool,
    realm_bound: bool,
    names_shapes: bool,
    inlined: Vec<InlinedCall>,
    scratch_width: usize,
}

#[quench_macros::ext(UjitBodyVm)]
impl Vm {
    /// Compiles and publishes a whole function as a Cranelift `u-jit` `LaneMethod`.
    /// Returns `LaneBodyOutcome::Declined` when ineligible so callers fall back cleanly to `b-jit`.
    pub fn ujit_body_work(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        parameters: &[Value],
        caller: &LaneView,
        widen_entries: bool,
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
        read_capture: &dyn Fn(u16, u16) -> Option<Value>,
    ) -> LaneBodyOutcome {
        #[cfg(not(feature = "jit"))]
        {
            let _ = (program, function, parameters, caller, widen_entries, direct, read_capture);
            return LaneBodyOutcome::Declined;
        }
        #[cfg(feature = "jit")]
        self.ujit_body_work_compiled(
            program,
            function,
            parameters,
            caller,
            widen_entries,
            direct,
            read_capture,
        )
    }

    #[cfg(feature = "jit")]
    fn ujit_body_work_compiled(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        parameters: &[Value],
        caller: &LaneView,
        widen_entries: bool,
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
        read_capture: &dyn Fn(u16, u16) -> Option<Value>,
    ) -> LaneBodyOutcome {
        if !self.specialized || !program.specialized {
            return LaneBodyOutcome::Declined;
        }
        let Some(body) = program.function_get(function as usize) else {
            return LaneBodyOutcome::Declined;
        };
        if !eligible_body(body) {
            return LaneBodyOutcome::Declined;
        }
        let root_code: Vec<WideInstruction> = body.instructions().collect();
        let Some((snapshot, deps, meta)) = self.snapshot_body(
            program,
            function,
            body,
            (&root_code, parameters, widen_entries),
            direct,
            read_capture,
        ) else {
            return LaneBodyOutcome::Declined;
        };
        let _ = caller;
        let exits = ExitTable::of_code(&root_code, &[]);
        let lowered = super::emit_loop::compile_loop(snapshot);
        publish_ujit_method(self, meta, lowered, deps, exits)
    }

    #[cfg(feature = "jit")]
    fn snapshot_body(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        body: &Function,
        (root_code, parameters, widen_entries): (&[WideInstruction], &[Value], bool),
        direct: &dyn Fn(&Self) -> Vec<DirectCandidates>,
        read_capture: &dyn Fn(u16, u16) -> Option<Value>,
    ) -> Option<(LoopSnapshot, LaneDependencies, PublishMeta)> {
        let constants = snapshot_constants(program);
        let inlined = build_inlined_unit(self, program, function, body, &constants);
        let field_table = build_body_field_table(self, program, &inlined.instructions);
        let globals = remap::remap_globals(self, program, &inlined);
        let direct_candidates = direct(self);
        let (_, mut natives) = self.callee_facts(program, function, root_code, &direct_candidates);
        remap::resolve_captured_math_natives(self, program, root_code, read_capture, &mut natives);
        remap::synthesize_math_natives(program, root_code, &mut natives);
        let reads = |site: u16| {
            self.native_field_read_descriptors(site).into_iter().map(Rc::new).collect()
        };
        let native_at = |u_off: usize| {
            let &(fn_id, orig_pc) = inlined.origin_map.get(u_off)?;
            (fn_id == function).then(|| natives.get(orig_pc as usize).copied().flatten()).flatten()
        };
        let site_inputs = SiteInputs {
            program,
            function_id: function,
            header: 0,
            instructions: &inlined.instructions,
            stores: true,
            reads: &reads,
            globals: Some(&globals),
            store_loads: &[],
            native_at: &native_at,
            stored_captures: &[],
        };
        let (mut admitted, sites, mut collect) =
            run_classification(&site_inputs, &field_table);
        let param_regs = collect_param_regs(body);
        let self_uses_captures = code_uses_captures(&inlined.instructions);
        let discover = super::calls::DiscoverInputs {
            program,
            function,
            inlined: &inlined,
            constants: &constants,
            direct_candidates: &direct_candidates,
            self_fast_ok: param_regs.len() == usize::from(body.params)
                && usize::from(body.params) <= super::calls::MAX_FAST_PARAMS,
            self_uses_captures,
        };
        let direct_calls =
            super::calls::discover_direct_calls(self, &discover, &mut admitted, &mut collect);
        let has_loops = detect_has_loops(&inlined.instructions);
        if (body.kind.is_arrow() && collect.uses_this)
            || !body_admitted(&inlined.instructions, &constants, program, &admitted, has_loops)
        {
            return None;
        }
        super::calls::bind_ujit_callees(function, &direct_candidates);
        fold_inline_deps(&inlined, &mut collect);
        let site_owners = remap::collect_site_owners(self, &inlined);
        let (realm_proof, uses_this) = (collect.realm_proof, collect.uses_this);
        let uses_captures = collect.uses_captures || self_uses_captures;
        let (shape_deps, dep_deps, field_caches, roots, mut stable) = settle_dependencies(collect);
        stable.sites = site_owners;
        let inlined_frames = inlined.meta.as_ref().map(|m| m.frames.to_vec()).unwrap_or_default();
        let scratch_width = usize::from(inlined.unit_registers.saturating_sub(inlined.caller_registers));
        let names_shapes = !shape_deps.is_empty() || !field_caches.is_empty();
        let meta = PublishMeta {
            function,
            caller_registers: inlined.caller_registers,
            addresses_locals: body.call_plan(program).addresses_locals,
            realm_bound: realm_proof.is_some(),
            names_shapes,
            inlined: inlined_frames,
            scratch_width,
        };
        let admit = BodyAdmit { admitted, has_loops, element_views: ElementViews::Dense };
        let facts = BodyFacts {
            sites, realm_proof, uses_captures, uses_this, stable, roots,
        };
        let mut snap = assemble_body_snapshot(self, (program, function, body, widen_entries, parameters), inlined, admit, facts);
        snap.param_regs = param_regs;
        snap.direct_calls = direct_calls;
        let deps = LaneDependencies {
            slots: snap.stable.slots.to_vec(),
            departure_shapes: dep_deps,
            field_caches,
            callees: Vec::new(),
        };
        Some((snap, deps, meta))
    }
}

fn collect_param_regs(body: &Function) -> Box<[u16]> {
    if usize::from(body.params) > super::calls::MAX_FAST_PARAMS {
        return Box::default();
    }
    let regs: Vec<u16> = (0..usize::from(body.params))
        .filter_map(|i| parameter_register(body, i).map(|r| r.raw()))
        .collect();
    if regs.len() == usize::from(body.params) {
        regs.into_boxed_slice()
    } else {
        Box::default()
    }
}

fn eligible_body(body: &Function) -> bool {
    body.handlers.is_empty()
        && !body.kind.is_async()
        && !body.kind.is_generator()
        && !body.code.is_empty()
        && body.code.len() <= MAX_UJIT_BODY_INSTRUCTIONS
}

fn detect_has_loops(code: &[WideInstruction]) -> bool {
    code.iter().enumerate().any(|(pc, &insn)| {
        let mut back = false;
        for_each_instruction_successor(pc, insn, |succ| back |= succ <= pc);
        back
    })
}

fn code_uses_captures(code: &[WideInstruction]) -> bool {
    code.iter()
        .any(|&insn| matches!(Operation::<u64, ()>::of(insn), Some(Operation::LoadCapture { .. })))
}

fn body_admitted(
    code: &[WideInstruction],
    constants: &[Value],
    program: &ResidualProgram,
    admitted: &BitSet,
    has_loops: bool,
) -> bool {
    if !admitted.contains(0) {
        return false;
    }
    let count = (0..code.len()).filter(|&i| admitted.contains(i)).count();
    if count * 4 < code.len() * 3 || loop_has_unadmitted_call(code, admitted) {
        return false;
    }
    (has_loops && has_admitted_cycle(code, 0, admitted))
        || has_admitted_return(code, constants, program, admitted)
}

fn loop_has_unadmitted_call(code: &[WideInstruction], admitted: &BitSet) -> bool {
    for (pc, &insn) in code.iter().enumerate() {
        let mut range = None;
        for_each_instruction_successor(pc, insn, |succ| {
            if succ <= pc {
                range = Some(succ..=pc);
            }
        });
        if let Some(span) = range
            && span.into_iter().any(|i| !admitted.contains(i) && Operation::<u64, ()>::is_plain_call(code[i]))
        {
            return true;
        }
    }
    false
}

fn has_admitted_return(
    code: &[WideInstruction],
    constants: &[Value],
    program: &ResidualProgram,
    admitted: &BitSet,
) -> bool {
    let method_sites = DecodeContext::of(program).method_sites;
    let constant_at = |idx: usize| super::input::decode_value_constant(constants, idx);
    let ctx = DecodeContext { constants: &[], constant_at: Some(&constant_at), method_sites };
    let mut seen = BitSet::new(code.len());
    let mut stack = vec![0usize];
    while let Some(pc) = stack.pop() {
        if !admitted.contains(pc) || !seen.insert(pc) {
            continue;
        }
        if super::input::decode_ujit_op::<u64, (), _>(code[pc], ctx, (|| (), ())).is_some_and(
            |(op, returns)| {
                returns
                    || matches!(
                        op,
                        Operation::Return { .. }
                            | Operation::Call(quench_runtime::staged::CallOperation::Site(
                                quench_runtime::staged::Invocation { returns: true, .. }
                            ))
                    )
            },
        ) {
            return true;
        }
        for_each_instruction_successor(pc, code[pc], |succ| {
            if succ < code.len() && !seen.contains(succ) {
                stack.push(succ);
            }
        });
    }
    false
}

fn build_body_field_table(
    vm: &Vm,
    program: &ResidualProgram,
    code: &[WideInstruction],
) -> Vec<Option<Vec<Rc<crate::compiled::NativeFieldLoad>>>> {
    let mut max_site = 0usize;
    for &insn in code {
        for (site, _) in Operation::<u64, ()>::field_cache_sites(insn, &program.field_sites) {
            max_site = max_site.max(usize::from(site) + 1);
        }
    }
    let mut table: Vec<Option<Vec<Rc<crate::compiled::NativeFieldLoad>>>> =
        (0..max_site).map(|_| None).collect();
    for (site, slot) in table.iter_mut().enumerate() {
        let loads: Vec<Rc<crate::compiled::NativeFieldLoad>> = vm
            .native_field_read_descriptors(site as u16)
            .into_iter()
            .map(Rc::new)
            .collect();
        if !loads.is_empty() {
            *slot = Some(loads);
        }
    }
    remap::synthesize_this_fields(code, &mut table);
    stored_after_reads(code, &mut table);
    table
}

fn observed_entry_types(
    body: &Function,
    parameters: &[Value],
    widen_entries: bool,
    unit_registers: u16,
) -> Box<[Type]> {
    let mut types = vec![Type::ANY; usize::from(unit_registers)];
    if widen_entries {
        return types.into_boxed_slice();
    }
    for idx in 0..usize::from(body.params).min(parameters.len()) {
        let Some(reg) = parameter_register(body, idx) else {
            continue;
        };
        let val = parameters[idx];
        types[reg.index()] = if val.as_int().is_some() {
            Type::INT32
        } else if val.as_bool().is_some() {
            BOOL_TYPE
        } else if val.as_number().is_some() {
            Type::NUMBER
        } else {
            Type::ANY
        };
    }
    types.into_boxed_slice()
}

fn unique_root_this_shape(
    instructions: &[WideInstruction],
    inline: Option<&super::inline::InlineMeta>,
    sites: &super::input::SnapSites,
) -> Option<ShapeId> {
    use quench_runtime::bytecode::{FieldBase, FieldLookup};
    let mut found: Option<ShapeId> = None;
    for (off, &insn) in instructions.iter().enumerate() {
        let is_root = inline.is_none_or(|m| {
            matches!(m.origin(off), crate::compiled::lane_unit::Origin::Caller(_))
        });
        if !is_root {
            continue;
        }
        let shape = match Operation::<u64, ()>::of(insn) {
            Some(Operation::GetField {
                base,
                lookup: FieldLookup::Atom { cache_site, .. },
                ..
            }) if base == FieldBase::THIS => {
                match super::input::lookup_sorted(&sites.field_reads, cache_site) {
                    Some(super::input::FieldReadSnap::Own(e)) => Some(e.shape),
                    Some(super::input::FieldReadSnap::Inherited { shape, .. }) => Some(*shape),
                    _ => None,
                }
            }
            Some(Operation::SetField { base: None, site, .. }) => {
                super::input::lookup_sorted(&sites.field_stores, site).map(|s| s.shape)
            }
            _ => None,
        };
        if let Some(s) = shape {
            match found {
                None => found = Some(s),
                Some(prev) if prev == s => {}
                Some(_) => return None,
            }
        }
    }
    found
}

fn assemble_body_snapshot(
    vm: &Vm,
    (program, function, body, widen_entries, parameters): (
        &ResidualProgram,
        u32,
        &Function,
        bool,
        &[Value],
    ),
    inlined: InlinedUnit,
    admit: BodyAdmit,
    facts: BodyFacts,
) -> LoopSnapshot {
    let len = inlined.instructions.len();
    let (widened, typed_rows) = remap::remap_specs(vm, &inlined);
    let analysis = remap::remap_analysis(program, &inlined, &admit.admitted);
    let live = program.shared_register_root_masks(function);
    let live_in_loop = (0..body.code.len()).map(|pc| live.and_then(|m| m.get(pc))).collect();
    let method_sites = DecodeContext::of(program).method_sites.to_vec().into_boxed_slice();
    let invariant_shapes: Box<[(quench_runtime::bytecode::Register, ShapeId)]> = Box::default();
    let this_shape = facts
        .uses_this
        .then(|| unique_root_this_shape(&inlined.instructions, inlined.meta.as_ref(), &facts.sites))
        .flatten();
    let entry_types = observed_entry_types(body, parameters, widen_entries, inlined.unit_registers);
    let sparse_constants = crate::compiled::osr_loop::collect_sparse_constants(
        &inlined.instructions,
        &program.constants,
        crate::compiled::facts::immediate,
    );
    LoopSnapshot {
        unit_kind: UnitKind::Body { function_id: function, params: body.params, has_loops: admit.has_loops },
        inline: inlined.meta,
        header: 0,
        backedge: len.saturating_sub(1) as u32,
        register_count: inlined.unit_registers,
        instructions: inlined.instructions.into_boxed_slice(),
        constants: sparse_constants,
        method_sites,
        live_in_loop,
        live_out: Box::default(),
        entry_types,
        widened,
        typed_rows,
        field_reads: facts.sites.field_reads.into_boxed_slice(),
        field_stores: facts.sites.field_stores.into_boxed_slice(),
        globals: facts.sites.globals.into_boxed_slice(),
        math_calls: facts.sites.math_calls.into_boxed_slice(),
        element_views: admit.element_views,
        invariant_shapes,
        this_shape,
        realm_proof: facts.realm_proof,
        crossing: Crossing::General,
        uses_captures: facts.uses_captures,
        uses_this: facts.uses_this,
        admitted: admit.admitted,
        no_overflow: analysis.no_overflow,
        no_neg_zero: analysis.no_neg_zero,
        non_negative_index: analysis.non_negative_index,
        within_bounds: analysis.within_bounds,
        stable: facts.stable,
        roots: facts.roots,
        dump_clif: native_dump_directory().is_some(),
        max_code_bytes: LANE_BODY_MAX_CODE_BYTES,
        param_regs: Box::default(),
        direct_calls: Box::default(),
    }
}

fn publish_ujit_method(
    vm: &mut Vm,
    meta: PublishMeta,
    lowered: super::UjitLowered,
    dependencies: LaneDependencies,
    exits: ExitTable,
) -> LaneBodyOutcome {
    let Ok(bytes) = lowered.code else {
        return LaneBodyOutcome::Declined;
    };
    let Some(memory) =
        code_heap::publishing("u-jit-body", meta.function as usize, || CodeMemory::new(&bytes))
    else {
        return LaneBodyOutcome::Declined;
    };
    if let (Some(dir), Some(clif)) = (native_dump_directory(), lowered.clif.as_deref()) {
        dump_native_code(dir, DumpSite::Body { function: meta.function, scalar: None }, &memory, clif, "");
    }
    // SAFETY: `emit_loop::compile_loop` lowers the `BodyEntry` ABI at offset 0.
    let entry = unsafe { std::mem::transmute::<*mut u8, BodyEntry>(memory.pointer()) };
    let proven = lowered
        .fast_offset
        .map(|off| (memory.pointer() as usize + off, Box::default()));
    let recovery_space = recovery_space_inlined(&meta.inlined);
    let method = LaneMethod {
        entry_facts: EntryFacts::of(meta.addresses_locals),
        dependencies,
        stable: lowered.stable,
        invalidation: quench_runtime::code_dependencies::Invalidation::default(),
        returns: ReturnFact::forget(Forget::Unpublished),
        _code: Some(memory),
        entry,
        resumes: Default::default(),
        scalar: None,
        proven,
        rows: None,
        recovery_space,
        fault_poll: false,
        names_shapes: meta.names_shapes,
        inlined: meta.inlined,
        exits,
        certificate: crate::compiled::checks_certificate::leaves_certificate(&ExitTable::default()),
        scratch_width: meta.scratch_width,
        framed: false,
        caller_registers: meta.caller_registers,
        frame_reach: 0,
        amortizes: true,
        calls: BodyCalls::of(Box::default(), false),
        closed: true,
        _records: Vec::new(),
        constructors: Box::default(),
        realm_bound: meta.realm_bound,
        summary: None,
        withdrawn: Default::default(),
    };
    let (mut facts, programs) = vm.fact_watch();
    programs
        .publish_lane_method(method, &mut facts)
        .map_or(LaneBodyOutcome::Declined, LaneBodyOutcome::Published)
}
