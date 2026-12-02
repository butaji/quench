//! Tests of the Cranelift emission of the staged operations.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::Region;
use quench_runtime::staged::object::Form;
use quench_runtime::{
    library_surface::Heap,
    tier_surface::{Cell, Object, PlainPropertyStorage},
};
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


/// Whether a site proved `form` reads an object stored as `storage` (`None`: values extras).
fn handles(form: Form, storage: Option<PlainPropertyStorage>) -> bool {
    match (form, storage) {
        (_, None) => false,
        (Form::Packed, Some(storage)) => storage == PlainPropertyStorage::PackedInline,
        (Form::Arena, Some(storage)) => storage == PlainPropertyStorage::Arena,
        (Form::Either, Some(_)) => true,
    }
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

