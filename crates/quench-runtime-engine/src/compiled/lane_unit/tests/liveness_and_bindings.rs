//! Lane unit tests: liveness and bindings.

use super::*;



#[test]
fn remapped_liveness_covers_synthesized_reads_without_loading_callee_registers_at_entry() {
    let program = quench_runtime::Engine::specialize(
        "function leaf(x) { return x + 1; } function caller(x) { return this.leaf(x) + 2; }",
        "inline-liveness.js",
    )
    .unwrap();
    let caller = function_named_id(&program, "caller");
    let leaf = function_named_id(&program, "leaf");
    let mut unit = remapped_unit(&program, caller, leaf);
    assert_eq!(unit.frames.len(), 1);
    let masks = unit
        .register_masks(&program, caller)
        .expect("covered remapped graph");
    for register in unit.caller_registers..unit.registers {
        assert!(
            !masks.is_live(0, register),
            "callee register {register} is defined by call admission"
        );
    }
    let (pc, instruction) = unit
        .instructions
        .iter()
        .enumerate()
        .find(|(pc, instruction)| {
            instruction.op().class() == Class::Move
                && matches!(unit.origins[*pc], Origin::Inlined { .. })
                && instruction.result_register() < unit.caller_registers
        })
        .expect("synthesized result move");
    assert!(
        masks.is_live(pc, instruction.register_b()),
        "return projection must retain its produced result"
    );
    drop(masks);
    assert_uncovered_widths_decline(&mut unit, &program, caller);
}

/// The id of the function named `name` in `program`.
fn function_named_id(program: &quench_runtime::ResidualProgram, name: &str) -> u32 {
    program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap() as u32
}

/// The unit of `caller` with its call to `leaf` inlined, as the remapped liveness tests build it.
fn remapped_unit(
    program: &quench_runtime::ResidualProgram,
    caller: u32,
    leaf: u32,
) -> crate::compiled::lane_unit::Unit {
    let body = program.function(caller as usize);
    let call = body
        .instructions()
        .position(|instruction| instruction.op().class() == Class::Call)
        .unwrap();
    let mut targets = vec![None; body.code.len()];
    targets[call] = Some(CallTarget {
        callee: CalleeBinding::Identity(Value::UNDEFINED),
        function: leaf,
    });
    let unit = unit(
        &program,
        caller,
        body,
        &|function, pc| {
            if function == caller {
                targets
                    .get(pc as usize)
                    .into_iter()
                    .flatten()
                    .copied()
                    .next()
                    .into_iter()
                    .collect()
            } else {
                Vec::new()
            }
        },
        &|function| program.function_get(function as usize),
    )
    .unwrap();
    unit
}

/// Uncovered register widths decline the remapped graph and keep the conservative recovery.
fn assert_uncovered_widths_decline(
    unit: &mut crate::compiled::lane_unit::Unit,
    program: &quench_runtime::ResidualProgram,
    caller: u32,
) {
    unit.registers = quench_runtime::compile::liveness::ROOT_MAP_REGISTERS + 1;
    assert!(
        unit.register_masks(&program, caller).is_none(),
        "uncovered widths retain conservative recovery"
    );
}

