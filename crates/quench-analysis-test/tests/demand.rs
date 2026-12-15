//! Demanded bits: an int32 sum wraps exactly where every reader observes only its low 32 bits.

mod common;

use common::named;
use quench_runtime::Engine;
use quench_runtime::bytecode::{ImmediateRole, WideInstruction};
use quench_runtime::staged::{self, DecodeContext, NumberOperation, Operation};

/// How many sums of `source`'s function `name` wrap, its operands given as int32s.
fn wrapping(source: &str, name: &str) -> usize {
    let program = Engine::specialize(source, "demand.js").unwrap_or_else(|errors| panic!("{errors:?}"));
    let function = program.function(named(&program, name));
    let code: Vec<WideInstruction> = function.instructions().collect();
    let context = DecodeContext::of(&program);
    let operation = |pc: usize| {
        let instruction = code[pc];
        let number = Operation::<(), ()>::decode(instruction, context).and_then(Operation::as_number);
        if let Some(step @ NumberOperation::IncDec(_)) = number.map(|number| number.0) {
            return Some(step);
        }
        if instruction.op().immediate_role() != ImmediateRole::BinaryOperator {
            return None;
        }
        let (left, right) = (instruction.operand_b(), instruction.operand_c());
        staged::numeric::int32_binary_operation(instruction.binary_operator(), instruction.result_register(), left, right)
    };
    // The forward facts: the parameters are int32s, and nothing else is proved (a sum of int32s is no int32).
    let homes = quench_runtime::bytecode::unfold::parameter_homes(function);
    let int32 = |_: usize, operand: quench_runtime::bytecode::Operand| {
        operand.register_index().is_some_and(|register| homes.iter().any(|&(_, home)| home == register))
    };
    let wraps = staged::demand::wraps(&code, usize::from(function.registers), operation, int32);
    wraps.wrapping.iter().count()
}

#[test]
fn a_sum_read_through_to_int32_wraps() {
    assert_eq!(wrapping("function f(a, b) { return (a + b) | 0; } f(1, 2);", "f"), 1);
}

#[test]
fn a_returned_sum_does_not_wrap() {
    assert_eq!(wrapping("function f(a, b) { var s = a + b; return s; } f(1, 2);", "f"), 0);
}

#[test]
fn a_chain_of_sums_under_to_int32_wraps_whole() {
    assert_eq!(wrapping("function f(a, b, c) { return (a + b - c) | 0; } f(1, 2, 3);", "f"), 2);
}

#[test]
fn a_sum_one_reader_observes_whole_does_not_wrap() {
    assert_eq!(wrapping("function f(a, b) { var s = a + b; var t = s | 0; return s + t; } f(1, 2);", "f"), 0);
}


#[test]
fn unreachable_reads_do_not_acquire_low_bits() {
    let program = Engine::specialize(
        "function f(a, b) { return a + b; return (a + b) | 0; }",
        "dead.js",
    ).unwrap();
    let f = program.function(named(&program, "f"));
    let code: Vec<_> = f.instructions().collect();
    let wraps = staged::demand::wraps(
        &code, usize::from(f.registers), |pc| Operation::number_of(code[pc]), |_, _| true,
    );
    let reached = quench_runtime::bytecode::reachable_from(&code, [0]);
    assert!((0..code.len()).any(|pc| !reached.contains(pc)));
    for pc in (0..code.len()).filter(|&pc| !reached.contains(pc)) {
        assert!((0..f.registers).all(|reg| !wraps.reads_low(pc, reg)));
    }
}

#[test]
fn a_whole_reader_on_a_loop_exit_revokes_the_chain() {
    let source = "function f(a,b,n) {
        let s = a + b;
        while (n--) { s = s + b; if (n === 3) return s; }
        return s | 0;
    }";
    assert_eq!(wrapping(source, "f"), 0);
}

#[test]
fn sparse_destinations_keep_their_identity_across_register_words() {
    let args = (0..193).map(|i| format!("a{i}")).collect::<Vec<_>>().join(",");
    let source = format!(
        "function f({args}) {{
            var x = a0 + a192;
            var y = a64 + a128;
            return (x | 0) + y;
        }}"
    );
    let program = Engine::specialize(&source, "sparse.js").unwrap();
    let function = program.function(named(&program, "f"));
    let code: Vec<_> = function.instructions().collect();
    let wraps = staged::demand::wraps(
        &code,
        usize::from(function.registers),
        |pc| Operation::number_of(code[pc]),
        |_, _| true,
    );
    let sums: Vec<_> = wraps.wrapping.iter().collect();
    assert_eq!(sums.len(), 1);
    let destination = code[sums[0]].defined_register().unwrap();
    let uses: Vec<_> = (0..code.len()).filter(|&pc| wraps.reads_low(pc, destination)).collect();
    assert_eq!(uses.len(), 1);
    for register in 0..function.registers {
        assert_eq!(wraps.reads_low(uses[0], register), register == destination);
    }
}
