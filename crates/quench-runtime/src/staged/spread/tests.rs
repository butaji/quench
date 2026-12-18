use super::*;
use crate::bytecode::{ImmediateLayout, Op, Register};
use crate::staged::{DecodeContext, HostStep};

type Row = Operation<u64, ()>;

const fn register(raw: u16) -> Register {
    Register::from_raw(raw)
}

fn decoded(op: Op, imm: u32) -> Option<Row> {
    Row::decode(WideInstruction::new(op, 4, 5, 6, imm), DecodeContext::EMPTY)
}

fn host_completes_at(row: &Row, destination: Register) {
    assert_eq!(
        row.host_step(),
        Some(HostStep {
            destination: Some(destination),
            names_activation: false,
        })
    );
}

fn assert_operands(call: GatheredCall, arguments: Arguments) {
    let operands = call.operands();
    assert_eq!(
        (operands.fixed, operands.list),
        (
            [
                Some(crate::bytecode::Operand::register(register(5))),
                Some(crate::bytecode::Operand::register(register(6)))
            ],
            arguments
        )
    );
    assert_eq!(
        operands.registers(&[]).collect::<Vec<_>>(),
        [register(5), register(6), register(7)]
    );
}

#[test]
fn a_spread_call_names_its_callee_receiver_and_one_argument_register() {
    let imm = ImmediateLayout::call_immediate(register(7), 1, false, false);
    for (op, passing) in [
        (Op::CallSpread, Passing::Iterable),
        (Op::CallArray, Passing::Array),
        (Op::CallRest, Passing::Rest),
    ] {
        let row = decoded(op, imm).expect("a spread call decodes");
        let (call, result) = row
            .gathered_call()
            .expect("a spread call is a gathered call");
        let arguments = Arguments::Window {
            first: register(7),
            count: 1,
        };
        assert_eq!(
            call,
            GatheredCall {
                callee: register(5),
                receiver: Some(register(6)),
                arguments,
                passing
            },
            "{op:?}"
        );
        assert_eq!(result, Some(register(4)));
        host_completes_at(&row, register(4));
        assert_operands(call, arguments);
    }
}

#[test]
fn a_direct_eval_spread_call_is_the_hosts() {
    let eval = ImmediateLayout::call_immediate(register(7), 1, true, false);
    assert!(
        decoded(Op::CallSpread, eval).is_none(),
        "an eval is the host's"
    );
}

#[test]
fn a_super_construction_passes_a_window_of_values() {
    let row = decoded(
        Op::Construct,
        ImmediateLayout::construct_immediate(2, true, false),
    )
    .expect("a super construction decodes");
    let (call, _) = row
        .gathered_call()
        .expect("a super construction is a gathered call");
    assert_eq!(
        call,
        GatheredCall {
            callee: register(5),
            receiver: None,
            arguments: Arguments::Window {
                first: register(6),
                count: 2,
            },
            passing: Passing::Values
        }
    );
    host_completes_at(&row, register(4));
    assert_eq!(
        call.operands().registers(&[]).collect::<Vec<_>>(),
        [register(5), register(6), register(7)]
    );
}

#[test]
fn an_applied_super_construction_passes_its_array() {
    let row = decoded(
        Op::Construct,
        ImmediateLayout::construct_immediate(0, true, true),
    )
    .expect("an applied super construction decodes");
    let (call, _) = row
        .gathered_call()
        .expect("an applied super construction is a gathered call");
    assert_eq!(
        call,
        GatheredCall {
            callee: register(5),
            receiver: None,
            arguments: Arguments::Window {
                first: register(6),
                count: 1,
            },
            passing: Passing::Array
        }
    );
    host_completes_at(&row, register(4));
}

#[test]
fn an_ordinary_construction_gathers_no_arguments() {
    assert!(
        decoded(
            Op::Construct,
            ImmediateLayout::construct_immediate(2, false, false)
        )
        .is_some_and(|row| row.gathered_call().is_none()),
        "an ordinary construction is a call the frame makes"
    );
}
