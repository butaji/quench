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
        if let Some(Operation::Number(step @ NumberOperation::IncDec(_))) = Operation::<(), ()>::decode(instruction, context) {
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
    wraps.wrapping.iter().filter(|&&wrapping| wrapping).count()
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

