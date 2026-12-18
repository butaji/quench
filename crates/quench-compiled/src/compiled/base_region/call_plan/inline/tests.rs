use crate::compiled_ext_traits::*;
use quench_emit::{FunctionBuilderContext};
use std::rc::Rc;
use crate::compiled::base_region::decode::{
    Source,
};
use crate::compiled::base_region::call_plan::{CallShape, DirectFacts};
use quench_bjit::numeric::Kind;
use quench_runtime::bytecode::unfold;
use quench_runtime::bytecode::{
    Class, Register, WideInstruction,
};
use quench_runtime::compile::liveness::RegisterMasks;
use quench_runtime::tier_surface::GlobalFact;
use quench_runtime::value::Value;
use crate::compiled::base_region::callees::Feedback;

use crate::compiled::base_region::call_plan::inline::*;
use oxc_ast::ast::BinaryOperator;
use quench_runtime::bytecode::{Op, Operand, RETURN_REGISTER};
use quench_runtime::code_dependencies::{DependentCode, PublishedCode};
use quench_runtime::staged::call::{CellFacts, ENTRY_ACTIVATES};
use quench_runtime::tier_surface::{
    GlobalCell, global_value_fact, note_global_write, record_global_value, subscribe_stamps,
};
use quench_runtime::vm::tier_policy::TierRows;

const SHAPE: CallShape = CallShape {
    call_pc: 9,
    callee: Register::from_raw(1),
    this: Register::from_raw(2),
    window: Register::from_raw(3),
    argc: 2,
    result: Register::from_raw(6),
    returning: false,
    form: crate::compiled::base_region::call_plan::CallForm::Plain,
    method: None,
    op: quench_runtime::bytecode::Op::Call,
};
/// The caller's registers: the callee's window starts here.
const BASE: Register = Register::from_raw(8);
const IDENTITY: u64 = 7;
const CALLER: u32 = 100;
const CALLEE: u32 = 101;

fn facts() -> DirectFacts {
    let cell = CellFacts {
        registers: 4,
        room: 4,
        params: 2,
        fill: quench_runtime::staged::call::FILL_ALL,
        entry: ENTRY_ACTIVATES as u8,
    };
    DirectFacts {
        callee: IDENTITY,
        cell: 0x1000,
        facts: cell,
        call: 0x3000,
        caller_base: 0x4000,
        function: 0,
        captures: 0,
        env: 0,
        capture: 0,
        global_this: None,
        lexical: false,
        registers: 4,
        construction: false,
        held: false,
        descriptor: 0,
    }
}

fn operand(register: Register) -> u16 {
    Operand::register(register).0
}

/// `function (a, b) { return a + b }` with parameters in registers 0 and 1: the add returns.
fn sum() -> Vec<WideInstruction> {
    vec![WideInstruction::new(
        Op::Binary,
        RETURN_REGISTER | 2,
        operand(0),
        operand(1),
        BinaryOperator::Addition as u32,
    )]
}

fn no_numbers(_: usize) -> Option<f64> {
    None
}

/// Registers 0 and 1 live before every instruction, the parameters.
fn parameters_live() -> RegisterMasks {
    RegisterMasks::Narrow(vec![0b11; 16].into())
}

fn no_field_site(_: usize) -> Option<crate::compiled::base_region::call_plan::inline::FieldSite> {
    None
}

fn callee<'f>(
    code: &'f [WideInstruction],
    homes: &'f [(u16, Register)],
    live: &'f RegisterMasks,
) -> Callee<'f> {
    Callee {
        function: CALLEE,
        identity: Value::from_bits(IDENTITY),
        code,
        registers: 4,
        homes,
        numbers: &no_numbers,
        values: &[],
        live,
        stable: None,
        captures: (0, 0),
        feedback: no_feedback(),
        reads: None,
        field_site: &no_field_site,
        undefined_register: None,
        allow_empty_return: false,
    }
}

/// The feedback of a callee no site has observed.
fn no_feedback() -> &'static Feedback {
    static NO_FEEDBACK: quench_stack::lazy::SharedLazy<quench_stack::lazy::Fresh<Feedback>> =
        quench_stack::lazy::SharedLazy::new(());
    NO_FEEDBACK.get(())
}

const HOMES: [(u16, Register); 2] = [(0, 0), (1, 1)];

fn rows(site: &InlineSite) -> Vec<(Kind, Option<u32>)> {
    site.rows
        .iter()
        .map(|row| (row.decoded.kind, row.decoded.target))
        .collect()
}

#[test]
fn a_small_arithmetic_callee_is_two_rows_over_the_argument_registers() {
    let (code, live, mut context) = (
        sum(),
        parameters_live(),
        Context::root(CALLER, BASE, &TierRows::Measured.table().stitch),
    );
    let site = InlineSite::plan(
        &SHAPE,
        &facts(),
        &callee(&code, &HOMES, &live),
        &mut context,
    )
    .expect("inlined");
    assert_eq!(
        rows(&site),
        [(Kind::Add, None), (Kind::Move, None)],
        "the add into a window register, and the move to the result"
    );
    let add = &site.rows[0].decoded;
    assert_eq!(add.dst, Some(BASE + 2));
    assert!(
        matches!(
            (add.a, add.b),
            (Some(Source::Register(3)), Some(Source::Register(4)))
        ),
        "parameters read the caller's argument registers"
    );
    assert_eq!(
        (site.proof, site.top),
        (Proof::Guard(SHAPE.callee, IDENTITY), u32::from(BASE) + 4)
    );
    assert_eq!(
        site.rows[0].live,
        [3, 4],
        "the parameters are live before the add, renamed to the argument registers"
    );
}

#[test]
fn a_written_parameter_is_copied_and_each_return_moves_and_jumps_past_the_rest() {
    let code = vec![
        WideInstruction::new(Op::JumpTrue, 1, 0, 0, 2),
        WideInstruction::new(Op::Return, 0, 0, 0, 0),
        WideInstruction::new(Op::Move, 0, 1, 0, 0),
        WideInstruction::new(Op::Return, 0, 0, 0, 0),
    ];
    let (live, mut context) = (
        parameters_live(),
        Context::root(CALLER, BASE, &TierRows::Measured.table().stitch),
    );
    let site = InlineSite::plan(
        &SHAPE,
        &facts(),
        &callee(&code, &HOMES, &live),
        &mut context,
    )
    .expect("inlined");
    let end = site.rows.len() as u32;
    assert_eq!(
        rows(&site),
        [
            (Kind::Move, None),
            (Kind::JumpTrue, Some(4)),
            (Kind::Move, None),
            (Kind::Jump, Some(end)),
            (Kind::Move, None),
            (Kind::Move, None)
        ]
    );
    assert_copied_parameter_row(&site);
}

fn assert_copied_parameter_row(site: &InlineSite) {
    assert_eq!(
        site.rows[0].pc, None,
        "the copy of the written parameter runs before the callee"
    );
    assert_eq!(
        site.rows[0].decoded.dst,
        Some(BASE),
        "only the parameter the callee writes is copied"
    );
    assert_eq!(site.rows[0].live, Vec::<Register>::new());
}

#[test]
fn a_callee_with_jumps_and_two_returns_keeps_its_jumps_as_rows_of_the_site() {
    let code = vec![
        WideInstruction::new(Op::Jump, 0, 0, 0, 2),
        WideInstruction::new(Op::Return, 0, 0, 0, 0),
        WideInstruction::new(Op::Return, 1, 0, 0, 0),
    ];
    let (live, mut context) = (
        parameters_live(),
        Context::root(CALLER, BASE, &TierRows::Measured.table().stitch),
    );
    let site = InlineSite::plan(
        &SHAPE,
        &facts(),
        &callee(&code, &HOMES, &live),
        &mut context,
    )
    .expect("inlined");
    assert_eq!(
        rows(&site),
        [(Kind::Jump, Some(1)), (Kind::Move, None)],
        "the return the jump skips is dead and makes no rows"
    );
    assert_eq!(
        site.rows.iter().map(|row| row.pc).collect::<Vec<_>>(),
        [Some(0), Some(2)]
    );
}

/// `function (x) { return x + 1 }` compiles to the returning add and an implicit `return undefined`
/// no path reaches: the site is the add and the move, as for a callee without the tail.
#[test]
fn the_unreachable_implicit_return_after_a_returning_instruction_makes_no_rows() {
    let mut code = sum();
    code.push(WideInstruction::new(Op::LoadConst, 2, 0, 0, 0));
    code.push(WideInstruction::new(Op::Return, 2, 0, 0, 0));
    let (live, mut context) = (
        parameters_live(),
        Context::root(CALLER, BASE, &TierRows::Measured.table().stitch),
    );
    let site = InlineSite::plan(
        &SHAPE,
        &facts(),
        &callee(&code, &HOMES, &live),
        &mut context,
    )
    .expect("inlined despite the dead tail");
    assert_eq!(rows(&site), [(Kind::Add, None), (Kind::Move, None)]);
}

#[test]
fn size_budget_opcode_recursion_depth_and_window_are_bounded_by_the_policy() {
    assert_size_budget_and_opcode_refusals();
    assert_depth_and_register_refusals();
    assert_argument_and_identity_refusals();
}

fn assert_size_budget_and_opcode_refusals() {
    let (policy, live) = (&TierRows::Measured.table().stitch, parameters_live());
    let long = vec![WideInstruction::new(Op::Move, 2, 0, 0, 0); policy.max_instructions + 1];
    let plan = |code: &[WideInstruction], context: &mut Context| {
        InlineSite::plan(&SHAPE, &facts(), &callee(code, &HOMES, &live), context).err()
    };
    assert_eq!(
        plan(
            &long,
            &mut Context::root(CALLER, BASE, &TierRows::Measured.table().stitch)
        ),
        Some(Refused::Size)
    );
    let mut spent = Context::root(CALLER, BASE, &TierRows::Measured.table().stitch);
    spent.budget = 0;
    assert_eq!(plan(&sum(), &mut spent), Some(Refused::Budget));
    let throws = vec![WideInstruction::new(Op::Throw, 0, 0, 0, 0)];
    assert_eq!(
        plan(
            &throws,
            &mut Context::root(CALLER, BASE, &TierRows::Measured.table().stitch)
        ),
        Some(Refused::Opcode(Class::Throw))
    );
    assert_eq!(
        plan(
            &sum(),
            &mut Context::root(CALLEE, BASE, &TierRows::Measured.table().stitch)
        ),
        Some(Refused::Recursion)
    );
}

fn assert_depth_and_register_refusals() {
    let (policy, live) = (&TierRows::Measured.table().stitch, parameters_live());
    let plan = |code: &[WideInstruction], context: &mut Context| {
        InlineSite::plan(&SHAPE, &facts(), &callee(code, &HOMES, &live), context).err()
    };
    let mut deep = Context::root(CALLER, BASE, &TierRows::Measured.table().stitch);
    deep.chain
        .extend((0..policy.max_depth as u32).map(|function| function + CALLEE + 1));
    assert_eq!(plan(&sum(), &mut deep), Some(Refused::Depth));
    let mut high = Context::root(CALLER, BASE, &TierRows::Measured.table().stitch);
    high.top = high.limit;
    assert_eq!(
        plan(&sum(), &mut high),
        Some(Refused::Unfold(unfold::Refused::Registers))
    );
}

fn assert_argument_and_identity_refusals() {
    let live = parameters_live();
    let (few, code) = ([HOMES[0], (2, 2)], sum());
    let missing = Callee {
        homes: &few,
        ..callee(&code, &HOMES, &live)
    };
    let site = InlineSite::plan(
        &SHAPE,
        &facts(),
        &missing,
        &mut Context::root(CALLER, BASE, &TierRows::Measured.table().stitch),
    )
    .expect("missing trailing argument should initialize to undefined");
    assert_eq!(site.rows[0].decoded.kind, Kind::Move);
    assert_eq!(site.rows[0].decoded.dst, Some(BASE + 2));
    assert_eq!(
        site.rows[0].decoded.a,
        Some(Source::Value(Value::UNDEFINED.to_bits()))
    );
    let record = DirectFacts {
        callee: IDENTITY + 1,
        ..facts()
    };
    assert_eq!(
        InlineSite::plan(
            &SHAPE,
            &record,
            &callee(&code, &HOMES, &live),
            &mut Context::root(CALLER, BASE, &TierRows::Measured.table().stitch)
        )
        .err(),
        Some(Refused::Identity)
    );
}

#[test]
fn a_returning_call_has_no_result_register_to_resume_into() {
    let (code, live, mut context) = (
        sum(),
        parameters_live(),
        Context::root(CALLER, BASE, &TierRows::Measured.table().stitch),
    );
    let returning = CallShape {
        returning: true,
        ..SHAPE
    };
    let site = InlineSite::plan(
        &returning,
        &facts(),
        &callee(&code, &HOMES, &live),
        &mut context,
    )
    .expect("inlined");
    assert_eq!((site.frame.result, site.frame.call), (None, SHAPE.call_pc));
    let site = InlineSite::plan(
        &SHAPE,
        &facts(),
        &callee(&code, &HOMES, &live),
        &mut Context::root(CALLER, BASE, &TierRows::Measured.table().stitch),
    )
    .expect("inlined");
    assert_eq!(site.frame.result, Some(SHAPE.result));
}

#[test]
fn a_global_callee_is_held_by_its_fact_and_a_redefinition_retires_the_code() {
    let table = quench_runtime::heap::new_table();
    let first =
        global_value_fact(table, GlobalCell::Slot(0)).expect("a cell nothing wrote is folded");
    let (code, live, mut context) = (
        sum(),
        parameters_live(),
        Context::root(CALLER, BASE, &TierRows::Measured.table().stitch),
    );
    let held = Callee {
        stable: Some(first),
        ..callee(&code, &HOMES, &live)
    };
    let site = InlineSite::plan(&SHAPE, &facts(), &held, &mut context).expect("inlined");
    assert_eq!(site.proof, Proof::Held(first));
    let published = Rc::new(PublishedCode::new(()));
    let reader: Rc<dyn DependentCode> = published.clone();
    assert!(subscribe_global_value(first, &reader));
    note_global_write(table, GlobalCell::Slot(0));
    assert!(
        !published.is_published(),
        "the redefinition retires the code"
    );
    assert!(
        !subscribe_global_value(first, &reader),
        "the old identity cannot be subscribed again"
    );
}

/// Subscribes `reader` to the global cell `fact` as a publication does: its record, then the subscription.
fn subscribe_global_value(fact: GlobalFact, reader: &Rc<dyn DependentCode>) -> bool {
    record_global_value(fact).is_some_and(|stamp| subscribe_stamps(&[stamp], reader))
}

#[test]
fn a_register_read_before_it_is_written_keeps_the_call() {
    let (code, live) = (sum(), RegisterMasks::Narrow(vec![0b111; 16].into()));
    let plan = InlineSite::plan(
        &SHAPE,
        &facts(),
        &callee(&code, &HOMES, &live),
        &mut Context::root(CALLER, BASE, &TierRows::Measured.table().stitch),
    );
    assert_eq!(
        plan.err(),
        Some(Refused::Unfold(unfold::Refused::Uninitialized))
    );
}

#[test]
fn a_refused_site_reserves_nothing_and_an_accepted_one_takes_budget() {
    let (live, mut context) = (
        parameters_live(),
        Context::root(CALLER, BASE, &TierRows::Measured.table().stitch),
    );
    let budget = context.budget;
    let throws = vec![WideInstruction::new(Op::Throw, 0, 0, 0, 0)];
    assert!(
        InlineSite::plan(
            &SHAPE,
            &facts(),
            &callee(&throws, &HOMES, &live),
            &mut context
        )
        .is_err()
    );
    assert_eq!(context.budget, budget);
    let code = sum();
    InlineSite::plan(
        &SHAPE,
        &facts(),
        &callee(&code, &HOMES, &live),
        &mut context,
    )
    .expect("inlined");
    assert_eq!(context.budget, budget - code.len());
}
