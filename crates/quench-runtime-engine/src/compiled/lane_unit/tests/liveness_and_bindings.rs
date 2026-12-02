//! Lane unit tests: liveness and bindings.

use super::*;

/// Bodies whose call is not restartable, and the recovery each must take.
const BINDING_PREFIX_CASES: [(&str, CallRecovery); 4] = [
    (
        "this.state=1;return this.next+1;",
        CallRecovery::Materialize,
    ),
    ("let x=0;while(x<4)x++;return x;", CallRecovery::RestartCall),
    (
        "let x=0;while(x<4)x++;this.state=x;return this.next+1;",
        CallRecovery::Materialize,
    ),
    (
        "this.next.value=1;return this.other+1;",
        CallRecovery::Materialize,
    ),
];



fn binding_prefix_caller(program: &quench_runtime::ResidualProgram) -> usize {
    let caller = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "run")
        })
        .unwrap();
    caller
}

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


/// The call targets of a call site: the leaf at the caller's call, nothing anywhere else.
fn call_targets(
    program: &quench_runtime::ResidualProgram,
    caller: u32,
    leaf: u32,
    function: u32,
    pc: u32,
) -> Vec<CallTarget> {
    if function == caller
        && program
            .function(caller as usize)
            .instructions()
            .nth(pc as usize)
            .is_some_and(|call| call.op().is_call())
    {
        vec![CallTarget {
            function: leaf,
            callee: CalleeBinding::Identity(Value::integer(0)),
        }]
    } else {
        Vec::new()
    }
}
