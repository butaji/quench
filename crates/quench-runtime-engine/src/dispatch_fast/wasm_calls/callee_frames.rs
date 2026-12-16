//! The lane's frame for a Wasm call: the running instance's record (`running_instance_address`) and the callee's
//! window of registers at the top of the value stack (`fill_callee_window`).
use super::*;

/// The address of the running instance's record (`Vm::wasm_instance_address`), cached on the lane
/// for the environment (its bits) and program it was found for. A record is one per environment
/// and program, so the address names the running instance.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn running_instance_address(cx: *mut LaneContext) -> usize {
    let env = instance_env_in_lane(cx);
    // SAFETY: the context outlives the lane run.
    let program = unsafe { (*cx).program };
    let (bits, cached, address) = unsafe { (*cx).wasm_table.instance_address };
    if bits == env.to_bits() && cached == program {
        return address;
    }
    let address = unsafe { vm(cx) }
        .wasm_instance_address(env, program)
        .unwrap_or(0);
    unsafe { (*cx).wasm_table.instance_address = (env.to_bits(), program, address) };
    address
}

/// The callee's frame at the top of the value stack: its registers filled with the shape's
/// initial value, its parameters from the call's arguments, and its `this`, environment and
/// capture from the caller's. Returns the frame's registers.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn fill_callee_window(
    vm: &mut Vm,
    r: Registers,
    i: &LaneInstruction,
    shape: ActivationShape,
) -> Registers {
    let stack = &mut vm.lane_stack;
    let window = stack.values.len();
    let count = shape.window_words();
    let arguments = ImmediateLayout::call_window_base(i.imm());
    let passed = ImmediateLayout::argument_count(i.imm()).min(shape.params);
    // SAFETY: capacity holds the window; each slot is written before the length covers it, and
    // no activation's window moves.
    unsafe {
        let registers = stack.values.as_mut_ptr().add(window);
        fill_window(registers, usize::from(shape.fill), shape.initial);
        fill_window(
            registers.add(usize::from(shape.registers)),
            usize::from(shape.locals),
            Value::UNDEFINED,
        );
        let mut offset = 0;
        while offset < passed {
            registers
                .add(usize::from(shape.parameters + offset))
                .write(r.get(arguments.offset(offset)));
            offset += 1;
        }
        stack.values.set_len(window + count + lane_values::CONTEXT);
        // A Wasm activation runs with its caller's receiver and environment (`ActivationState::of`).
        Registers(registers).set_this(r.this());
        Registers(registers).set_env(r.env());
        Registers(registers).set_capture(r.capture());
        Registers(registers)
    }
}
