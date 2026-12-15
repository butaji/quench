//! A fused frame return becomes a definition and a continuation when a call is unfolded.
use quench_runtime::bytecode::unfold::{Body, Refused, UnfoldSite, read_registers, unfold};
use quench_runtime::bytecode::{Op, Operand, RETURN_REGISTER, WideInstruction};

const SITE: UnfoldSite = UnfoldSite {
    result: 0,
    this: 1,
    window: 2,
    argc: 2,
    base: 4,
};

fn returning_binary(destination: u16, right: u16) -> WideInstruction {
    WideInstruction::new(
        Op::Binary,
        destination | RETURN_REGISTER,
        Operand::register(0).0,
        Operand::register(right).0,
        0,
    )
}

fn body(code: &[WideInstruction]) -> Body<'_> {
    Body {
        code,
        registers: 3,
        homes: &[(0, 0), (1, 1)],
    }
}

#[test]
fn a_returned_result_may_reuse_a_parameter_without_writing_the_caller() {
    let code = [returning_binary(0, 1)];
    assert_eq!(read_registers(code[0]).unwrap(), [0, 1]);
    let unit = unfold(body(&code), SITE).unwrap();
    assert_eq!(unit.aliases, [(1, SITE.window + 1)]);
    let [copy, sum, result] = unit.code.as_slice() else {
        panic!("expected a parameter copy, binary operation and result copy");
    };
    assert_eq!(copy.result_register(), SITE.base);
    assert_eq!(sum.defined_register(), Some(SITE.base));
    assert_eq!(sum.operand_b(), Operand::register(SITE.base));
    assert_eq!(sum.operand_c(), Operand::register(SITE.window + 1));
    assert_eq!(result.result_register(), SITE.result);
}

#[test]
fn a_returning_operation_still_requires_initialized_inputs() {
    let code = [returning_binary(2, 2)];
    assert!(matches!(
        unfold(body(&code), SITE),
        Err(Refused::Uninitialized)
    ));
}
