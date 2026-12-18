//! A fused frame return becomes a definition and a continuation when a call is unfolded.
use quench_runtime::bytecode::unfold::{Body, Refused, UnfoldSite, read_registers, unfold};
use quench_runtime::bytecode::{Op, Operand, Register, RETURN_REGISTER, WideInstruction};

const fn reg(raw: u16) -> Register {
    Register::from_raw(raw)
}

const SITE: UnfoldSite = UnfoldSite {
    result: reg(0),
    this: reg(1),
    window: reg(2),
    argc: 2,
    base: reg(4),
};

fn returning_binary(destination: u16, right: Register) -> WideInstruction {
    WideInstruction::new(
        Op::Binary,
        destination | RETURN_REGISTER,
        Operand::register(reg(0)).0,
        Operand::register(right).0,
        0,
    )
}

fn body(code: &[WideInstruction]) -> Body<'_> {
    const HOMES: [(u16, Register); 2] = [(0, reg(0)), (1, reg(1))];
    Body {
        code,
        registers: 3,
        homes: &HOMES,
        undefined_register: None,
        allow_empty_return: false,
    }
}

#[test]
fn a_returned_result_may_reuse_a_parameter_without_writing_the_caller() {
    let code = [returning_binary(0, reg(1))];
    assert_eq!(read_registers(code[0]).unwrap(), [reg(0), reg(1)]);
    let unit = unfold(body(&code), SITE).unwrap();
    assert_eq!(unit.aliases, [(reg(1), SITE.window.offset(1))]);
    assert!(unit.undefined_homes.is_empty());
    let [copy, sum, result] = unit.code.as_slice() else {
        panic!("expected a parameter copy, binary operation and result copy");
    };
    assert_eq!(copy.result_register(), SITE.base);
    assert_eq!(sum.defined_register(), Some(SITE.base));
    assert_eq!(sum.operand_b(), Operand::register(SITE.base));
    assert_eq!(sum.operand_c(), Operand::register(SITE.window.offset(1)));
    assert_eq!(result.result_register(), SITE.result);
}

#[test]
fn a_returning_operation_still_requires_initialized_inputs() {
    let code = [returning_binary(2, reg(2))];
    assert!(matches!(
        unfold(body(&code), SITE),
        Err(Refused::Uninitialized)
    ));
}

#[test]
fn missing_trailing_arguments_and_empty_return_initialize_undefined_homes() {
    use quench_runtime::bytecode::RETURN_NO_VALUES;
    const HOMES: [(u16, Register); 2] = [(0, reg(0)), (1, reg(1))];
    let code = [WideInstruction::new(Op::Return, 2, RETURN_NO_VALUES, 0, 0)];
    let unit = unfold(
        Body {
            code: &code,
            registers: 3,
            homes: &HOMES,
            undefined_register: Some(reg(2)),
            allow_empty_return: true,
        },
        UnfoldSite { argc: 1, ..SITE },
    )
    .unwrap();
    assert_eq!(unit.aliases, [(reg(0), SITE.window)]);
    assert_eq!(unit.undefined_homes, [SITE.base.offset(1), SITE.base.offset(2)]);
    let [result] = unit.code.as_slice() else {
        panic!("expected a single completion move for empty return");
    };
    assert_eq!(result.result_register(), SITE.result);
    assert_eq!(result.operand_b(), Operand::register(SITE.base.offset(2)));
}
