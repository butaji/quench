//! Demanded bits: an int32 sum wraps exactly where every reader observes only its low 32 bits.

mod common;

use common::named;
use quench_runtime::Engine;
use quench_runtime::bytecode::{Function, ImmediateRole, Operand, Register, WideInstruction};
use quench_runtime::staged::demand::Demand;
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
    let demands = common::solved_from_script(source, name).demand;
    let wraps = staged::demand::wraps(&code, usize::from(function.registers), operation, parameters_are_int32(function), &demands);
    wraps.wrapping_proofs().count()
}

/// The forward facts: the parameters are int32s, and nothing else is proved (a sum of int32s is no int32).
fn parameters_are_int32(function: &Function) -> impl Fn(usize, Operand) -> bool + '_ {
    let homes = quench_runtime::bytecode::unfold::parameter_homes(function);
    move |_: usize, operand: Operand| {
        operand.register_index().is_some_and(|register| homes.iter().any(|&(_, home)| home == register))
    }
}

#[test]
fn a_sum_read_through_to_int32_wraps() {
    assert_eq!(wrapping("function f(a, b) { return (a + b) | 0; } f(1, 2);", "f"), 1);
}

#[test]
fn a_sum_with_int32_operands_read_through_to_int32_wraps_its_low_bits() {
    let source = "function f(a, b) { return (a + b) | 0; } f(1, 2);";
    let program = Engine::specialize(source, "wrap.js").unwrap();
    let function = program.function(named(&program, "f"));
    let code: Vec<WideInstruction> = function.instructions().collect();
    let homes = quench_runtime::bytecode::unfold::parameter_homes(function);
    let int32 = |_: usize, operand: quench_runtime::bytecode::Operand| {
        operand.register_index().is_some_and(|register| homes.iter().any(|&(_, home)| home == register))
    };
    let demands = common::solved(source, "f").demand;
    let wraps = staged::demand::wraps(
        &code,
        usize::from(function.registers),
        |pc| Operation::number_of(code[pc]),
        int32,
        &demands,
    );
    let sum = wraps.wrapping_proofs().next().expect("the sum wraps");
    assert_eq!(wraps.proof_at(sum.pc()).unwrap().pc(), sum.pc());
    assert!(wraps.proof_at(sum.pc() + 1).is_none());
    assert!(wraps.proof_at(code.len()).is_none());
    assert!(wraps.reads_at(code.len()).is_none());
    let after = wraps.reads_at(sum.pc() + 1).expect("the sum's successor");
    assert!(after.reads_low(code[sum.pc()].defined_register().unwrap()));
}

#[test]
fn a_returned_sum_does_not_wrap() {
    assert_eq!(wrapping("function f(a, b) { var s = a + b; return s; } f(1, 2);", "f"), 0);
}

#[test]
fn a_sum_feeding_a_sum_of_int32s_wraps_both() {
    assert_eq!(wrapping("function f(a, b, c) { return (a + b - c) | 0; } f(1, 2, 3);", "f"), 2);
}

#[test]
fn a_sum_with_a_double_operand_passes_no_low_bits_to_its_other_operand() {
    let source = "function f(b, c) { var a = b + c; return (a + 0.5) | 0; } f(1, 2);";
    assert_eq!(wrapping(source, "f"), 0);
    assert_eq!(arithmetic_demands(source, "f"), [Demand::Whole, Demand::Low32]);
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
    let demands = common::solved("function f(a, b) { return a + b; return (a + b) | 0; }", "f").demand;
    let wraps = staged::demand::wraps(
        &code, usize::from(f.registers), |pc| Operation::number_of(code[pc]), |_, _| true, &demands,
    );
    let reached = quench_runtime::bytecode::reachable_from(&code, [0]);
    assert!((0..code.len()).any(|pc| !reached.contains(pc)));
    for pc in (0..code.len()).filter(|&pc| !reached.contains(pc)) {
        let proof = wraps.reads_at(pc).expect("a pc of the code");
        assert!((0..f.registers).map(Register::from_raw).all(|reg| !proof.reads_low(reg)));
    }
}

#[test]
fn a_whole_reader_on_a_loop_exit_revokes_the_chain() {
    let source = "function f(a,b,n) {
        let s = a + b;
        while (n--) { s = s + b; if (n === 3) return s; }
        return s | 0;
    } f(1, 2, 3);";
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
    let demands = common::solved(&source, "f").demand;
    let wraps = staged::demand::wraps(
        &code,
        usize::from(function.registers),
        |pc| Operation::number_of(code[pc]),
        |_, _| true,
        &demands,
    );
    let sums: Vec<_> = wraps.wrapping_proofs().map(|proof| proof.pc()).collect();
    assert_eq!(sums.len(), 1);
    let destination = code[sums[0]].defined_register().unwrap();
    let reads = |pc: usize| wraps.reads_at(pc).is_some_and(|proof| proof.reads_low(destination));
    let uses: Vec<_> = (0..code.len()).filter(|&pc| reads(pc)).collect();
    assert_eq!(uses.len(), 1);
    let proof = wraps.reads_at(uses[0]).expect("a pc of the code");
    for register in (0..function.registers).map(Register::from_raw) {
        assert_eq!(proof.reads_low(register), register == destination);
    }
}

/// The demand after each arithmetic instruction of `name` on its defined register, in program order.
fn arithmetic_demands(source: &str, name: &str) -> Vec<Demand> {
    let program = Engine::specialize(source, "demand.js").unwrap_or_else(|errors| panic!("{errors:?}"));
    let function = program.function(named(&program, name));
    let code: Vec<WideInstruction> = function.instructions().collect();
    let solved = common::solved(source, name);
    (0..code.len())
        .filter(|&pc| matches!(Operation::number_of(code[pc]), Some(NumberOperation::Arithmetic(_))))
        .map(|pc| solved.demand.after(pc, code[pc].defined_register().unwrap()))
        .collect()
}

#[test]
fn a_sum_read_only_through_to_int32_is_low32() {
    assert_eq!(arithmetic_demands("function f(a, b) { return (a + b) | 0; } f(1, 2);", "f"), [Demand::Low32]);
}

#[test]
fn a_sum_only_tested_for_truth_is_truthiness() {
    assert_eq!(arithmetic_demands("function f(x) { if (x + 1) return 1; return 0; } f(1);", "f"), [Demand::Truthiness]);
}

#[test]
fn an_unused_product_is_unread() {
    let demands = arithmetic_demands("function f(x) { x * 2; return 0; } f(1);", "f");
    assert!(!demands.is_empty());
    assert!(demands.iter().all(|&demand| demand == Demand::Unread));
}
