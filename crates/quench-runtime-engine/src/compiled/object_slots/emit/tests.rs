//! Tests of the Cranelift emission of the staged operations.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::Region;
use quench_runtime::staged::ic;
use quench_runtime::staged::object::{Form, PackedAccess, own_layout, read_slot};
use quench_runtime::staged::slot_store::store_flat;
use quench_runtime::typed_ir::Representation;
use quench_runtime::vm::switches::with_float_slots;
use quench_runtime::{
    library_surface::Heap,
    tier_surface::{Cell, Object, PlainPropertyStorage},
};
mod float_updates;
mod object_reads;

/// Objects of every storage form, with their values: narrow and wide, inline and spilled,
/// plain and marked as prototypes.
fn objects_of_every_form(heap: &mut Heap) -> Vec<(Value, Vec<Value>)> {
    let wide = quench_runtime::value_vec::INLINE_PROPERTY_COUNT + 2;
    for shape in 1..=wide {
        heap.register_property_shape(shape as u32, shape, None);
    }
    let reference = heap.alloc(Cell::Error("reference".into()));
    let mut objects = Vec::new();
    for prototype in [false, true] {
        for values in [
            vec![Value::number(7.0), reference],
            vec![Value::number(0.5), Value::NULL],
            (0..wide).map(|index| Value::number(index as f64)).collect(),
        ] {
            let object = heap.alloc_object(Object::new(Value::NULL));
            for (slot, value) in values.iter().enumerate() {
                heap.property_add(object, *value, slot as u32 + 1);
            }
            if prototype {
                heap.object_record_mut(object).unwrap().mark_as_prototype();
            }
            objects.push((object, values));
        }
    }
    objects
}

fn two_word_signature(isa: &dyn cranelift_codegen::isa::TargetIsa) -> Signature {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 2]);
    signature.returns.push(AbiParam::new(types::I64));
    signature
}

fn deleted_miss(builder: &mut FunctionBuilder, miss: ir::Block) {
    builder.switch_to_block(miss);
    let deleted = builder
        .ins()
        .iconst(types::I64, Value::DELETED.to_bits() as i64);
    builder.ins().return_(&[deleted]);
}

fn loop_blocks(builder: &mut FunctionBuilder) -> (ir::Block, ir::Block, ir::Block, ir::Block) {
    (
        builder.create_block(),
        builder.create_block(),
        builder.create_block(),
        builder.create_block(),
    )
}

fn header_params(builder: &mut FunctionBuilder, header: ir::Block) -> (ir::Value, ir::Value) {
    (
        builder.append_block_param(header, types::I64),
        builder.append_block_param(header, types::I64),
    )
}

fn return_total(builder: &mut FunctionBuilder, exit: ir::Block, total: ir::Value) {
    builder.switch_to_block(exit);
    builder.ins().return_(&[total]);
}

fn record_field(builder: &mut FunctionBuilder, payload: ir::Value, index: ir::Value) -> ir::Value {
    let base = super::super::emit_js_record_base(
        builder,
        payload,
        std::mem::offset_of!(super::super::JsStepDispatch, head.object_record_base),
    );
    let record = builder.ins().iadd(base, index);
    Emit {
        builder,
        property_values: None,
        gate: None,
        payload: None,
    }
    .load_u64(Region::ObjectSlots.mutable(), record, 8)
}

fn call_sig_helper(
    builder: &mut FunctionBuilder,
    helper: ir::SigRef,
    payload: ir::Value,
    index: ir::Value,
) {
    let target = builder.ins().iconst(types::I64, 8);
    builder
        .ins()
        .call_indirect(helper, target, &[payload, index]);
}

/// Native code reading `slot` of a record proved to be in `form`, or `DELETED` where it leaves.
fn compiled_own_read(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    form: Form,
    slot: u16,
) -> CodeMemory {
    let signature = two_word_signature(isa);
    let mut native = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut native, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let [record, base] = builder.block_params(entry).try_into().unwrap();
    let miss = builder.create_block();
    let mut stage = Emit {
        builder: &mut builder,
        property_values: Some(base),
        gate: None,
        payload: None,
    };
    let inline = quench_runtime::staged::object::inline_storage(&mut stage, record);
    let layout = own_layout(
        &mut stage,
        record,
        inline,
        form,
        usize::from(slot) + 1,
        PackedAccess::Reload,
        miss,
    )
    .unwrap();
    let value = read_slot(&mut stage, layout, slot, Representation::Tagged);
    builder.ins().return_(&[value]);
    deleted_miss(&mut builder, miss);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    compile_native_function(native, isa, usize::MAX, CodeMemory::new).unwrap()
}

/// Whether a site proved `form` reads an object stored as `storage` (`None`: values extras).
fn handles(form: Form, storage: Option<PlainPropertyStorage>) -> bool {
    match (form, storage) {
        (_, None) => false,
        (Form::Packed, Some(storage)) => storage == PlainPropertyStorage::PackedInline,
        (Form::Arena, Some(storage)) => storage == PlainPropertyStorage::Arena,
        (Form::Either, Some(_)) => true,
    }
}

/// Native code running `string_char_code_at` of the string value over the string records,
/// or `DELETED` where a row leaves.
fn compiled_char_code_at(isa: &dyn cranelift_codegen::isa::TargetIsa) -> CodeMemory {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 3]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut native = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut native, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let [records, string, index] = builder.block_params(entry).try_into().unwrap();
    let miss = builder.create_block();
    let mut stage = Emit {
        builder: &mut builder,
        property_values: None,
        gate: None,
        payload: None,
    };
    let flat =
        quench_runtime::staged::strings::flat_string(&mut stage, records, string, miss).unwrap();
    let code = quench_runtime::staged::strings::string_char_code_at(&mut stage, flat, index, miss)
        .unwrap();
    builder.ins().return_(&[code]);
    deleted_miss(&mut builder, miss);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    compile_native_function(native, isa, usize::MAX, CodeMemory::new).unwrap()
}

/// A function summing the 32-bit word at offset 8 of its first parameter, read through
/// `Emit` in the body of a counted loop over its second.
fn word_summed_in_a_loop(isa: &dyn cranelift_codegen::isa::TargetIsa, at: Access) -> ir::Function {
    let signature = two_word_signature(isa);
    let mut function = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    regions::declare_regions(&mut function);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let (entry, header, body, exit) = loop_blocks(&mut builder);
    builder.append_block_params_for_function_params(entry);
    let (sum, index) = header_params(&mut builder, header);
    let total = builder.append_block_param(exit, types::I64);
    builder.switch_to_block(entry);
    let [base, count] = builder.block_params(entry).try_into().unwrap();
    let zero = builder.ins().iconst(types::I64, 0);
    builder.ins().jump(header, &[zero.into(), zero.into()]);
    builder.switch_to_block(header);
    let more = builder.ins().icmp(IntCC::UnsignedLessThan, index, count);
    builder.ins().brif(more, body, &[], exit, &[sum.into()]);
    builder.switch_to_block(body);
    let word = Emit {
        builder: &mut builder,
        property_values: None,
        gate: None,
        payload: None,
    }
    .load_u32(at, base, 8);
    let next_sum = builder.ins().iadd(sum, word);
    let next_index = builder.ins().iadd_imm_u(index, 1);
    builder
        .ins()
        .jump(header, &[next_sum.into(), next_index.into()]);
    return_total(&mut builder, exit, total);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
}

/// The opcode and flags of every memory access of `function`.
fn accesses(function: &ir::Function) -> Vec<(ir::Opcode, MemFlagsData)> {
    function
        .layout
        .blocks()
        .flat_map(|block| function.layout.block_insts(block))
        .filter_map(|inst| {
            function.dfg.insts[inst]
                .memflags_data(&function.dfg)
                .map(|flags| (function.dfg.insts[inst].opcode(), flags))
        })
        .collect()
}

/// A loop that reads the object record base in its body, with or without a helper call
/// beside the read, optimized by Cranelift; the base loads it keeps, in the loop and out.
fn record_base_loads_after_optimizing(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    with_call: bool,
) -> (usize, usize) {
    let signature = two_word_signature(isa);
    let mut function =
        ir::Function::with_name_signature(UserFuncName::user(0, 0), signature.clone());
    regions::declare_regions(&mut function);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let helper = builder.import_signature(signature);
    let (entry, header, body, exit) = loop_blocks(&mut builder);
    builder.append_block_params_for_function_params(entry);
    let (sum, index) = header_params(&mut builder, header);
    let total = builder.append_block_param(exit, types::I64);
    builder.switch_to_block(entry);
    let [payload, count] = builder.block_params(entry).try_into().unwrap();
    let zero = builder.ins().iconst(types::I64, 0);
    builder.ins().jump(header, &[zero.into(), zero.into()]);
    builder.switch_to_block(header);
    let more = builder.ins().icmp(IntCC::UnsignedLessThan, index, count);
    builder.ins().brif(more, body, &[], exit, &[sum.into()]);
    builder.switch_to_block(body);
    let field = record_field(&mut builder, payload, index);
    let sum_next = builder.ins().iadd(sum, field);
    if with_call {
        call_sig_helper(&mut builder, helper, payload, index);
    }
    let index_next = builder.ins().iadd_imm_u(index, 1);
    builder
        .ins()
        .jump(header, &[sum_next.into(), index_next.into()]);
    return_total(&mut builder, exit, total);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    record_base_loads_kept(function, isa)
}

/// The record base loads of `function` once Cranelift optimizes it, in a loop and out.
fn record_base_loads_kept(
    function: ir::Function,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) -> (usize, usize) {
    let mut compiling = cranelift_codegen::Context::for_function(function);
    compiling
        .optimize(
            isa,
            &mut cranelift_codegen::control::ControlPlane::default(),
        )
        .unwrap();
    compiling.flowgraph();
    compiling.compute_loop_analysis();
    let record_base = regions::flags(Region::RecordBases.readonly()).alias_region();
    let (mut inside, mut outside) = (0, 0);
    for block in compiling.func.layout.blocks() {
        for inst in compiling.func.layout.block_insts(block) {
            let flags = compiling.func.dfg.insts[inst].memflags_data(&compiling.func.dfg);
            if flags.is_some_and(|flags| flags.alias_region() == record_base) {
                if compiling.loop_analysis.innermost_loop(block).is_some() {
                    inside += 1
                } else {
                    outside += 1
                }
            }
        }
    }
    (inside, outside)
}

fn float_update_signature(isa: &dyn cranelift_codegen::isa::TargetIsa) -> Signature {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([
        AbiParam::new(types::I64),
        AbiParam::new(types::I64),
        AbiParam::new(types::F64),
        AbiParam::new(types::F64),
    ]);
    signature
}

fn entry_params(builder: &mut FunctionBuilder) -> [ir::Value; 4] {
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    builder.block_params(entry).try_into().unwrap()
}

fn integrate_velocity(
    stage: &mut Emit<'_, '_>,
    record: ir::Value,
    velocity: ir::Value,
    mass: ir::Value,
    dx: ir::Value,
    mag: ir::Value,
) {
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT.payload_offset as i32,
    );
    let pull = stage.builder.ins().fmul(dx, mass);
    let pull = stage.builder.ins().fmul(pull, mag);
    let updated = stage.builder.ins().fsub(velocity, pull);
    store_flat(stage, payload, 0, (updated, Representation::Float64));
}

/// Native code running `record.slot0 -= dx * record.slot1 * mag` over a record whose arena values
/// are raw doubles (`Representation::Float64`), and its CLIF.
fn compiled_float_update(isa: &dyn cranelift_codegen::isa::TargetIsa) -> (CodeMemory, String) {
    let signature = float_update_signature(isa);
    let mut native = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut native, &mut context);
    let [record, base, dx, mag] = entry_params(&mut builder);
    let miss = builder.create_block();
    let mut stage = Emit {
        builder: &mut builder,
        property_values: Some(base),
        gate: None,
        payload: None,
    };
    let inline = quench_runtime::staged::object::inline_storage(&mut stage, record);
    let layout = own_layout(
        &mut stage,
        record,
        inline,
        Form::Arena,
        2,
        PackedAccess::Reload,
        miss,
    )
    .unwrap();
    let velocity = read_slot(&mut stage, layout, 0, Representation::Float64);
    let mass = read_slot(&mut stage, layout, 1, Representation::Float64);
    integrate_velocity(&mut stage, record, velocity, mass, dx, mag);
    builder.ins().return_(&[]);
    builder.switch_to_block(miss);
    builder.ins().return_(&[]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    let clif = native.display().to_string();
    (
        compile_native_function(native, isa, usize::MAX, CodeMemory::new).unwrap(),
        clif,
    )
}

/// How Cranelift writes an immediate in its CLIF text: decimal below ten thousand, else hex in
/// groups of four digits from the right (`0x2000_0000`).
fn clif_immediate(value: u64) -> String {
    if value < 10_000 {
        return value.to_string();
    }
    let digits = format!("{value:x}");
    let mut groups = Vec::new();
    let mut rest = digits.as_str();
    while rest.len() > 4 {
        let (head, tail) = rest.split_at(rest.len() - 4);
        groups.push(tail);
        rest = head;
    }
    groups.push(rest);
    groups.reverse();
    format!("0x{}", groups.join("_"))
}

/// The CLIF of a formed own read of `slot` through layout id `id`, as the lane lowers a
/// single-shape field read with a hint: `IcOp::GuardLayout` of the id, then the slot read in
/// the form the id names (`ic::form_of_layout`).
fn formed_own_read_clif(isa: &dyn cranelift_codegen::isa::TargetIsa, id: u32, slot: u16) -> String {
    let signature = two_word_signature(isa);
    let mut native = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut native, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let [record, base] = builder.block_params(entry).try_into().unwrap();
    let miss = builder.create_block();
    let mut stage = Emit {
        builder: &mut builder,
        property_values: Some(base),
        gate: None,
        payload: None,
    };
    let ops = [
        ic::IcOp::GuardLayout(id),
        ic::IcOp::LoadSlot {
            slot,
            form: ic::form_of_layout(id),
            storage_len: usize::from(slot) + 1,
            rep: Representation::Tagged,
        },
    ];
    let value = ic::run(&mut stage, &ops, ic::Reached::bare(record), None, miss)
        .expect("a load ends the read");
    builder.ins().return_(&[value]);
    deleted_miss(&mut builder, miss);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    native.display().to_string()
}
