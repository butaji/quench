//! Lane region lowering tests: loop and read lowering.

use super::*;

#[test]
fn unavailable_fault_page_declines_before_changing_canonical_registers() {
    if !super::super::FAULT_POLL_SUPPORTED {
        return;
    }
    let program = quench_runtime::Engine::specialize(
        "function count(n){n=n|0;let sum=0;for(let i=0;i<n;i=(i+1)|0)sum=(sum+1)|0;return sum;}",
        "missing-poll.js",
    )
    .unwrap();
    let function = program.function(1);
    let unit = super::super::lane_unit::unit(&program, 1, function, &|_, _| Vec::new(), &|_| None)
        .unwrap();
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let region = lower_without_poll(&program, &unit, &*isa);
    let code =
        compile_native_function(region.function, &*isa, usize::MAX, CodeMemory::new).unwrap();
    let entry = unsafe { std::mem::transmute::<*mut u8, super::super::BodyEntry>(code.pointer()) };
    let mut frame = super::super::BodyRunContext::new();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
    bind_frame(&mut frame, &mut vm);
    let before = vec![Value::number(7.0); usize::from(unit.caller_registers)];
    let mut registers = before.clone();
    // No resumable page is lent, so this entry must leave before touching a
    // poll or executing any guest operation. The canonical inputs stay exact.
    let BodyReturn {
        status,
        value: word,
    } = unsafe {
        entry(
            &mut frame.context,
            Value::UNDEFINED.to_bits(),
            0,
            registers.as_mut_ptr().cast(),
        )
    };
    assert_eq!(status, NATIVE_JS_STOPPED);
    assert_eq!(word, 0);
    assert_eq!(registers, before);
}

#[test]
fn own_field_reads_take_no_arena_bound() {
    let program = quench_runtime::Engine::specialize(
        include_str!("../../../../../quench-runtime/tests/fixtures/own-slot-proofs.js"),
        "own-slot-proofs.js",
    )
    .unwrap();
    let id = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "readPair")
        })
        .unwrap();
    let fields = own_field_loads(&program, id);
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let unit = super::super::lane_unit::unit(
        &program,
        id as u32,
        program.function(id),
        &|_, _| Vec::new(),
        &|_| None,
    )
    .unwrap();
    let native = lower_prefix_native(&program, id, &unit, fields, &*isa);
    let bounds = arena_bound_reads(&native);
    // A live object's run lies inside the arena (`object_slots::arena_range`): neither read
    // compares it with the arena's length.
    assert_eq!(bounds, 0, "own field reads take no arena bound:\n{native}");
}

/// The field loads of `program`'s function `id`: its `left` and `right` own slots, by cache site.
fn own_field_loads(
    program: &quench_runtime::ResidualProgram,
    id: usize,
) -> Vec<Option<Vec<NativeFieldLoad>>> {
    flat_table(
        program
            .function(id)
            .instructions()
            .filter_map(|instruction| {
                if instruction.op().class() == Class::GetField
                    && let Some(FieldLookup::Atom {
                        atom, cache_site, ..
                    }) = instruction.field_lookup()
                    && let Some(slot) = ["left", "right"]
                        .iter()
                        .position(|name| *name == &program.atoms[atom as usize])
                {
                    Some((
                        usize::from(cache_site),
                        vec![NativeFieldLoad {
                            shape: 0,
                            holder: None,
                            slot: slot as u16,
                            storage_len: 2,
                            storage: None,
                            ty: Type::ANY,
                            inherited: None,
                            function_shape: false,
                            raw_double: false,
                            formed: None,
                            holder_id: None,
                        }],
                    ))
                } else {
                    None
                }
            }),
    )
}

/// The lowering of `program`'s function `id` over `unit` and `fields`, with a prefix coverage.
fn lower_prefix_native(
    program: &quench_runtime::ResidualProgram,
    id: usize,
    unit: &super::super::lane_unit::Unit,
    fields: Vec<Option<Vec<NativeFieldLoad>>>,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) -> ir::Function {
    let region = lower_request(
        &program,
        id as u32,
        &unit,
        LaneHelpers::Process(&[std::ptr::null(); LaneHelper::COUNT]),
        &fields,
        &Default::default(),
        VmFacts::STATIC,
        &[],
        &BTreeMap::new(),
        &[],
        &*isa,
        &NO_ENTRY_FIELDS,
        &[],
        (&[], &[], &[]),
        &[],
        &[],
        Coverage::Prefix,
        Completion::Body,
        ElementViews::Dense,
        true,
    )
    .unwrap();
    region.function
}

/// The reads of an arena bound (a length compare) in `native`, which own field reads never make.
fn arena_bound_reads(native: &ir::Function) -> usize {
    native.layout.blocks().flat_map(|block| native.layout.block_insts(block))
        .filter(|&instruction| {
            let ir::InstructionData::IntCompare { cond: IntCC::UnsignedLessThanOrEqual, args, .. }
                = native.dfg.insts[instruction] else { return false };
            let ir::ValueDef::Result(length, _) = native.dfg.value_def(native.dfg.resolve_aliases(args[1]))
                else { return false };
            matches!(native.dfg.insts[length], ir::InstructionData::Load { offset, .. }
                if i32::from(offset) == quench_runtime::value_vec::NATIVE_PROPERTY_BUFFER_LAYOUT.length as i32)
        }).count()
}

#[test]
fn number_loops_keep_f64_values_and_proofs_across_the_backedge() {
    let program = quench_runtime::Engine::specialize(
        include_str!("../../../../../quench-runtime/tests/fixtures/typed-lane-numbers.js"),
        "typed-lane-numbers.js",
    )
    .unwrap();
    let id = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "accumulate")
        })
        .unwrap();
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let unit = super::super::lane_unit::unit(
        &program,
        id as u32,
        program.function(id),
        &|_, _| Vec::new(),
        &|_| None,
    )
    .unwrap();
    let region = lower_number_loop(&program, id, &unit, &*isa);
    let native = region.function;
    let arithmetic = loop_arithmetic(&native);
    assert_eq!(arithmetic, 3, "{native}");
}

/// The opcodes of `native`'s loops that are float arithmetic, which must be the only per-element work.
fn loop_arithmetic(native: &ir::Function) -> usize {
    let cfg = cranelift_codegen::flowgraph::ControlFlowGraph::with_function(&native);
    let mut dominators = cranelift_codegen::dominator_tree::DominatorTree::new();
    dominators.compute(&native, &cfg);
    let mut loops = cranelift_codegen::loop_analysis::LoopAnalysis::new();
    loops.compute(&native, &cfg, &dominators);
    assert_eq!(loops.loops().count(), 1, "{native}");
    let mut arithmetic = 0;
    for block in native
        .layout
        .blocks()
        .filter(|block| loops.innermost_loop(*block).is_some())
    {
        for instruction in native.layout.block_insts(block) {
            let opcode = native.dfg.insts[instruction].opcode();
            assert!(
                !matches!(opcode, ir::Opcode::Bitcast | ir::Opcode::Band),
                "no boxing/unboxing or repeated tag check in the Number loop: {instruction}: {native}"
            );
            arithmetic += usize::from(matches!(
                opcode,
                ir::Opcode::Fadd | ir::Opcode::Fsub | ir::Opcode::Fmul
            ));
        }
    }
    arithmetic
}

/// Lowers the typed Number residual of `program`'s function `id` over `unit`, which must have a native entry.
fn lower_number_loop(
    program: &quench_runtime::ResidualProgram,
    id: usize,
    unit: &super::super::lane_unit::Unit,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) -> LoweredRegion {
    let region = lower_request(
        &program,
        id as u32,
        &unit,
        LaneHelpers::Process(&[std::ptr::null(); LaneHelper::COUNT]),
        &[],
        &Default::default(),
        VmFacts::STATIC,
        &[],
        &BTreeMap::new(),
        &[],
        &*isa,
        &NO_ENTRY_FIELDS,
        &[],
        (&[], &[], &[]),
        &[],
        &[],
        Coverage::Prefix,
        Completion::Body,
        ElementViews::Dense,
        true,
    )
    .expect("typed Number residual");
    assert!(region.native > 0);
    region
}

/// `Coverage::Loop` lowers only the loop, treats its backedge as a native branch, and
/// leaves at the exact PC of every edge out of it.
#[test]
fn loop_coverage_lowers_only_the_loop() {
    let program = quench_runtime::Engine::specialize(
        "function accumulate(x) { let s = 0; for (let i = 0; i < x; i++) { s = (s + i) | 0; } return s; } accumulate(4);",
        "loop-coverage.js").unwrap();
    let id = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "accumulate")
        })
        .unwrap() as u32;
    let function = program.function(id as usize);
    let unit = plain_unit(function);
    let (header, backedge) = loop_header_and_backedge(&unit);
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let region = specialized_loop(&program, id, &unit, header, backedge, &*isa);
    assert!(region.native > 0, "the loop runs natively");
    let native = region.function;
    let cfg = cranelift_codegen::flowgraph::ControlFlowGraph::with_function(&native);
    let mut dominators = cranelift_codegen::dominator_tree::DominatorTree::new();
    dominators.compute(&native, &cfg);
    let mut loops = cranelift_codegen::loop_analysis::LoopAnalysis::new();
    loops.compute(&native, &cfg, &dominators);
    assert_eq!(loops.loops().count(), 1, "one native loop: {native}");
}

/// The header and the back edge of the loop in `unit`: its last backward jump, as a pair.
fn loop_header_and_backedge(unit: &super::super::lane_unit::Unit) -> (usize, usize) {
    let (header, backedge) = unit
        .instructions
        .iter()
        .enumerate()
        .find_map(|(pc, instruction)| {
            (instruction.op().immediate_role()
                == quench_runtime::bytecode::ImmediateRole::JumpTarget
                && (instruction.jump_target() as usize) <= pc)
                .then(|| (instruction.jump_target() as usize, pc))
        })
        .expect("the function has a loop");
    (header, backedge)
}

/// Specializes `program`'s function `id` over `unit` to its loop from `header` to `backedge`.
fn specialized_loop(
    program: &quench_runtime::ResidualProgram,
    id: u32,
    unit: &super::super::lane_unit::Unit,
    header: usize,
    backedge: usize,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) -> LoweredRegion {
    let region = RegionSpecializer {
        function_id: id,
        unit: &unit,
        admitted: crate::compiled::admission::test_unit(),
        helpers: LaneHelpers::Process(&[std::ptr::null(); LaneHelper::COUNT]),
        fields: &[],
        global_reads: &Default::default(),
        facts: VmFacts::STATIC,
        generic: &[],
        direct: &BTreeMap::new(),
        frame_captures: &[],
        isa: &*isa,
        entry_fields: &NO_ENTRY_FIELDS,
        number_reads: &[],
        int_entries: &[],
        number_entries: &[],
        string_entries: &[],
        typed_captures: &[],
        int_captures: &[],
        typed_kinds: &[],
        plan: loop_plan(header, backedge),
    }
    .specialize(&program)
    .expect("the loop lowers");
    region
}

/// The plan of a loop region from `header` to `backedge`: its bounds are entered, and it polls.
fn loop_plan(header: usize, backedge: usize) -> RegionPlan {
    RegionPlan {
        entry_bounds: true,
        coverage: Coverage::Loop {
            header,
            backedge,
            poll: true,
        },
        completion: Completion::Body,
        views: ElementViews::Dense,
    }
}

/// Lowers the loop of `program`'s function 1 over `unit` without a resumable fault poll, as the
/// unavailable-page test enters it.
fn lower_without_poll(
    program: &quench_runtime::ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) -> LoweredRegion {
    let helpers = LaneHelpers::Process(LaneHelper::addresses());
    let region = lower_request(
        &program,
        1,
        &unit,
        helpers,
        &[],
        &Default::default(),
        VmFacts::STATIC,
        &[],
        &BTreeMap::new(),
        &[],
        &*isa,
        &NO_ENTRY_FIELDS,
        &[],
        (&[], &[], &[]),
        &[],
        &[],
        Coverage::Full,
        Completion::Body,
        ElementViews::Dense,
        true,
    )
    .unwrap();
    assert!(region.fault_poll);
    region
}

/// Binds `frame`'s dispatch to `vm`'s native storage, as the entry expects.
fn bind_frame(frame: &mut super::super::BodyRunContext, vm: &mut quench_runtime::vm::Vm) {
    frame.dispatch.refresh_object_bases(&vm);
    frame.dispatch.bind_native_storage(vm);
    frame.context.adapter_payload = (&mut frame.dispatch as *mut JsStepDispatch).cast();
    assert_eq!(frame.context.poll_start, 0);
}
