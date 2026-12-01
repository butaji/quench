//! Lane region lowering tests: barrier and shape stores.

use super::*;

#[test]
fn admitted_integer_stores_do_not_repeat_heap_barrier_checks() {
    let program = quench_runtime::Engine::specialize(
        "function write(o, value) { o.value=value; return value; }",
        "store-proof.js",
    )
    .unwrap();
    let function = program.function(1);
    let mut fields = int32_set_field_loads(function);
    assert_eq!(
        fields.iter().flatten().count(),
        1,
        "the test must exercise a profiled store"
    );
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let unit = super::super::lane_unit::unit(&program, 1, function, &|_, _| Vec::new(), &|_| None)
        .unwrap();
    for ty in [Type::INT32, Type::ANY] {
        fields.iter_mut().flatten().next().unwrap()[0].ty = ty;
        let native = lowered_store(&program, &unit, &fields, Coverage::Full, &*isa);
        let barrier = native.layout.blocks().flat_map(|block| native.layout.block_insts(block))
            .any(|instruction| matches!(native.dfg.insts[instruction], ir::InstructionData::Load { offset, .. }
                if i32::from(offset) == std::mem::offset_of!(JsStepDispatch, head.object_mark_blocks) as i32));
        assert_eq!(
            barrier,
            ty == Type::ANY,
            "only the admitted integer excludes a heap edge:\n{native}"
        );
    }
}

/// The lowering of `program`'s function 1 over `unit` with `fields`, as the store tests lower it.
fn lowered_store(
    program: &quench_runtime::ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    fields: &Vec<Option<Vec<NativeFieldLoad>>>,
    coverage: Coverage,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) -> ir::Function {
    let region = lower_request(
        &program,
        1,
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
        coverage,
        Completion::Body,
        ElementViews::Dense,
        true,
    )
    .unwrap();
    region.function
}

#[test]
fn a_loop_of_leaving_stores_reads_the_invalidation_word_once_on_its_entering_edge() {
    // Two stores, one per branch: each branch's block reads the word unless the loop holds it.
    let program = quench_runtime::Engine::specialize(
        "function fill(o, n, f) { for (let i=0;i<n;i=(i+1)|0) { if (f) o.y=i; else o.y=0; } }",
        "store-hold.js",
    )
    .unwrap();
    let function = program.function(1);
    let fields = int32_set_field_loads(function);
    let unit = super::super::lane_unit::unit(&program, 1, function, &|_, _| Vec::new(), &|_| None)
        .unwrap();
    let (backedge, header) = loop_edge(&unit);
    let word = quench_runtime::code_dependencies::Invalidation::default();
    let atoms = quench_runtime::bitset::BitSet::default();
    let facts = VmFacts {
        online: Some(OnlineFacts {
            method_cache_atoms: &atoms,
            invalidation: word.address(),
            constants: &[],
            instanceofs: &|_| None,
            shape_stable: &|_| false,
            names: None,
            own_constant: &|_| None,
            root_constant: &|_| None,
        }),
        ..VmFacts::STATIC
    };
    let native = lower_loop(&program, &unit, fields, facts, header, backedge);
    let address = word.address() as i64;
    let reads = invalidation_reads(&native, address);
    assert_eq!(
        reads, 1,
        "the loop's stores hold the invalidation word from its entering edge alone:\n{native}"
    );
}

/// The loads of the set-field sites of `function`, each an own int32 slot of one shape.
fn int32_set_field_loads(
    function: &quench_runtime::bytecode::Function,
) -> Vec<Option<Vec<NativeFieldLoad>>> {
    flat_table(
        function
            .instructions()
            .filter(|instruction| instruction.op().is_set_field())
            .map(|instruction| {
                (
                    usize::from(instruction.cache_site_index()),
                    vec![NativeFieldLoad {
                        shape: 0,
                        holder: None,
                        slot: 0,
                        storage_len: 1,
                        storage: None,
                        ty: Type::INT32,
                        inherited: None,
                        function_shape: false,
                        raw_double: false,
                        formed: None,
                        holder_id: None,
                    }],
                )
            }),
    )
}

/// The back edge and the header of the loop closing `unit`, the last backward jump.
fn loop_edge(unit: &super::super::lane_unit::Unit) -> (usize, usize) {
    let (backedge, header) = unit
        .instructions
        .iter()
        .enumerate()
        .filter_map(|(pc, instruction)| {
            (matches!(
                crate::compiled::decoded(instruction),
                Some(quench_runtime::staged::Operation::Jump)
            ) && instruction.jump_target() as usize <= pc)
                .then_some((pc, instruction.jump_target() as usize))
        })
        .last()
        .expect("the loop closes with a backward jump");
    (backedge, header)
}

/// Lowers `program`'s loop over `unit` with `fields` and `facts`, entered at `header`.
fn lower_loop(
    program: &quench_runtime::ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    fields: Vec<Option<Vec<NativeFieldLoad>>>,
    facts: VmFacts<'_>,
    header: usize,
    backedge: usize,
) -> ir::Function {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let native = lower_request(
        &program,
        1,
        &unit,
        LaneHelpers::Process(&[std::ptr::null(); LaneHelper::COUNT]),
        &fields,
        &Default::default(),
        facts,
        &[],
        &BTreeMap::new(),
        &[],
        &*isa,
        &NO_ENTRY_FIELDS,
        &[],
        (&[], &[], &[]),
        &[],
        &[],
        Coverage::Loop {
            header,
            backedge,
            poll: true,
        },
        Completion::Body,
        ElementViews::Dense,
        true,
    )
    .unwrap()
    .function;
    native
}

/// The loads of the invalidation word's address in `native`, as `address`.
fn invalidation_reads(native: &ir::Function, address: i64) -> usize {
    native
        .layout
        .blocks()
        .flat_map(|block| native.layout.block_insts(block))
        .filter(|&instruction| {
            matches!(native.dfg.insts[instruction], ir::InstructionData::Load { arg, .. }
            if constant_word(&native, arg) == Some(address))
        })
        .count()
}

#[test]
fn object_shape_proofs_survive_verified_control_flow_edges() {
    let program = quench_runtime::Engine::specialize(
        "function subject(o, flag) { let value=o.left; if(flag) value+=1; return value+o.right; }",
        "shape-edges.js",
    )
    .unwrap();
    let function = program.function(1);
    let fields = left_right_loads(&program, function);
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let unit = super::super::lane_unit::unit(&program, 1, function, &|_, _| Vec::new(), &|_| None)
        .unwrap();
    let native = lowered_store(&program, &unit, &fields, Coverage::Prefix, &*isa);
    let shapes = native.layout.blocks().flat_map(|block| native.layout.block_insts(block))
        .filter(|&instruction| matches!(native.dfg.insts[instruction], ir::InstructionData::Load { offset, .. }
            if i32::from(offset) == quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT.auxiliary_offset as i32
                && native.dfg.value_type(native.dfg.inst_results(instruction)[0]) == types::I32))
        .count();
    // The implicit receiver has its entry projection; o needs one shape
    // proof, shared by both paths to its second field read.
    assert_eq!(shapes, 2, "the CFG must carry the proven shape:\n{native}");
}

/// The field loads of `program`'s `subject`: its `left` and `right` own slots of one shape.
fn left_right_loads(
    program: &quench_runtime::ResidualProgram,
    function: &quench_runtime::bytecode::Function,
) -> Vec<Option<Vec<NativeFieldLoad>>> {
    flat_table(function.instructions().filter_map(|instruction| {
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
    }))
}

#[test]
fn a_number_store_emits_no_barrier_and_a_heap_value_store_emits_one() {
    assert_eq!(
        barrier_tests("function write(o) { o.value=1; }", Type::INT32),
        0,
        "an int32 fact folds the barrier away"
    );
    assert_eq!(
        barrier_tests("function write(o, v) { o.value=v; }", Type::ANY),
        1,
        "an unknown value is tested once"
    );
}

#[test]
fn a_shape_the_owner_already_proved_is_not_tested_again() {
    let names = ["left", "right"];
    let once = shape_tests("function subject(o) { return o.left; }", &names);
    let twice = shape_tests("function subject(o) { return o.left + o.right; }", &names);
    assert!(once > 0, "the first read tests the shape");
    assert_eq!(
        twice, once,
        "the second read of the same object tests nothing"
    );
}
