//! Lane-frame write-backs at calls: a register is stored once per definition, not once per call.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// `run` of `source`, lowered as a lane region from its first loop header.
fn loop_unit_and_header(
    program: &quench_runtime::ResidualProgram,
    caller: usize,
) -> (super::super::lane_unit::Unit, usize) {
    let unit = super::super::lane_unit::unit(
        program,
        caller as u32,
        program.function(caller),
        &|_, _| Vec::new(),
        &|id| program.function_get(id as usize),
    )
    .unwrap();
    let header = quench_runtime::bytecode::back_edges_of(unit.instructions.iter().copied())
        .map(|(_, header)| header)
        .min()
        .unwrap();
    (unit, header)
}

pub(crate) fn lower_loop(source: &str, file: &str) -> ir::Function {
    let program = quench_runtime::Engine::specialize(source, file).unwrap();
    let caller = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == "run")
        })
        .unwrap();
    let (unit, header) = loop_unit_and_header(&program, caller);
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let addresses = LaneHelper::addresses();
    let region = lower_request(
        &program,
        caller as u32,
        &unit,
        LaneHelpers::Process(addresses),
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
        Coverage::PrefixFrom(header),
        Completion::Body,
        ElementViews::Dense,
        true,
    )
    .expect("loop region");
    cranelift_codegen::verify_function(&region.function, &*isa).unwrap();
    region.function
}

/// The `(offset, address, value)` of each store in the hot blocks, or in the cold ones.
pub(crate) fn stores(function: &ir::Function, cold: bool) -> Vec<(i32, ir::Value, ir::Value)> {
    function
        .layout
        .blocks()
        .filter(|block| function.layout.is_cold(*block) == cold)
        .flat_map(|block| function.layout.block_insts(block))
        .filter_map(|inst| match function.dfg.insts[inst] {
            ir::InstructionData::Store { args, offset, .. } => Some((
                i32::from(offset),
                function.dfg.resolve_aliases(args[1]),
                function.dfg.resolve_aliases(args[0]),
            )),
            _ => None,
        })
        .collect()
}

#[ignore = "v2-jit's call write-back stores one register twice (6 stores, 5 distinct); dedupe in the lowering"]
#[test]
fn calls_write_back_a_register_once_per_definition() {
    let function = lower_loop(
        "function run(g,n){let t=0,i=0;while(i<n){g(i);g(i);g(i);t=(t+i)|0;i=(i+1)|0;}return t;}",
        "home-calls.js",
    );
    let stores = stores(&function, false);
    let mut distinct = stores.clone();
    distinct.sort_by_key(|(offset, address, value)| (*offset, address.index(), value.index()));
    distinct.dedup();
    assert_eq!(
        stores.len(),
        distinct.len(),
        "a call stored a register its frame slot already held: {function}"
    );
}
