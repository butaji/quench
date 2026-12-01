use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::Class;
#[path = "lowering_tests/barrier_and_shape_stores.rs"]
mod barrier_and_shape_stores;
#[path = "lowering_tests/loop_and_read_lowering.rs"]
mod loop_and_read_lowering;

/// The constant `value` is in `native`, where an `iconst` defines it.
pub(super) fn constant_word(native: &ir::Function, value: ir::Value) -> Option<i64> {
    let definition = native.dfg.value_def(value).inst()?;
    match native.dfg.insts[definition] {
        ir::InstructionData::UnaryImm { imm, .. } => Some(imm.bits()),
        _ => None,
    }
}

/// The loads of the object mark blocks (the store barrier's test) in the lowering of
/// `source`'s `write`, whose one store site folds an own slot of type `slot`.
fn barrier_tests(source: &str, slot: Type) -> usize {
    let program = quench_runtime::Engine::specialize(source, "store-barrier.js").unwrap();
    let function = program.function(1);
    let fields = flat_table(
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
                        ty: slot,
                        inherited: None,
                        function_shape: false,
                        raw_double: false,
                        formed: None,
                        holder_id: None,
                    }],
                )
            }),
    );
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let unit = super::super::lane_unit::unit(&program, 1, function, &|_, _| Vec::new(), &|_| None)
        .unwrap();
    let region = lower(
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
        Coverage::Full,
        Completion::Body,
        ElementViews::Dense,
        true,
    )
    .unwrap();
    let native = region.function;
    // The dispatch table is a loaded pointer; a mark word at the same offset inside a block
    // (an address the barrier computed) is the same barrier, not a second one.
    let loaded = |value| {
        matches!(native.dfg.value_def(value), ir::ValueDef::Result(def, _)
        if matches!(native.dfg.insts[def], ir::InstructionData::Load { .. }))
    };
    native.layout.blocks().flat_map(|block| native.layout.block_insts(block))
        .filter(|instruction| matches!(native.dfg.insts[*instruction], ir::InstructionData::Load { offset, arg, .. }
            if i32::from(offset) == std::mem::offset_of!(JsStepDispatch, head.object_mark_blocks) as i32 && loaded(arg))).count()
}

/// The shape tests (an int32 shape word compared for equality) of the lowering of `source`'s
/// `subject`, whose sites read `names` as own slots of one shape.
fn shape_tests(source: &str, names: &[&str]) -> usize {
    let program = quench_runtime::Engine::specialize(source, "shape-tests.js").unwrap();
    let function = program.function(1);
    let fields = flat_table(function.instructions().filter_map(|instruction| {
        if instruction.op().class().eq(&Class::GetField)
            && let Some(FieldLookup::Atom {
                atom, cache_site, ..
            }) = instruction.field_lookup()
            && let Some(slot) = names
                .iter()
                .position(|name| *name == &program.atoms[atom as usize])
        {
            Some((
                usize::from(cache_site),
                vec![NativeFieldLoad {
                    shape: 0,
                    holder: None,
                    slot: slot as u16,
                    storage_len: names.len(),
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
    }));
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let unit = super::super::lane_unit::unit(&program, 1, function, &|_, _| Vec::new(), &|_| None)
        .unwrap();
    let region = lower(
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
        Coverage::Prefix,
        Completion::Body,
        ElementViews::Dense,
        true,
    )
    .unwrap();
    let native = region.function;
    native.layout.blocks().flat_map(|block| native.layout.block_insts(block))
        .filter(|&instruction| matches!(native.dfg.insts[instruction], ir::InstructionData::IntCompare { cond: IntCC::Equal, args, .. }
            if native.dfg.value_type(args[0]) == types::I32)).count()
}

/// A plain unit over the function's own code, without inlining: the shape the loop
/// tier hands the region specializer.
fn plain_unit(function: &quench_runtime::bytecode::Function) -> super::super::lane_unit::Unit {
    let instructions: Vec<_> = function.instructions().collect();
    let count = instructions.len();
    super::super::lane_unit::Unit {
        instructions,
        origins: (0..count)
            .map(|pc| super::super::lane_unit::Origin::Caller(pc as u32))
            .collect(),
        frames: Vec::new(),
        markers: Vec::new(),
        caller_registers: function.registers,
        registers: function.registers,
        end: count as u32,
    }
}
