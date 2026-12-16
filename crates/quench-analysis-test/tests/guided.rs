//! The product of the concrete stage and the abstract stage (`Guided`): a condition the abstract
//! half decides takes its own path on the inner stage, and the inner stage's arms run only where
//! the abstract half leaves them undecided.

use quench_runtime::Value;
use quench_runtime::bytecode::{Op, Register, WideInstruction};
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot, constant_word};
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::abstract_word::AbstractCond;
use quench_runtime::staged::closed_world::Facts;
use quench_runtime::staged::guided::{Guided, GuidedFrame};
use quench_runtime::staged::{Concrete, Constant, DecodeContext, Frame, Operation, Stage, step};
use std::cell::Cell;

fn concrete() -> Concrete {
    Concrete::new()
}

#[test]
fn guard_the_abstract_half_proves_holds_never_calls_the_inner_guard() {
    let mut inner = concrete();
    let facts = Facts::unsolved(Default::default());
    // The inner condition is false, so the inner guard would refuse: the abstract half's proof
    // that it holds means the inner guard is never asked.
    let holds = Guided::run(&mut inner, &facts, |guided| {
        guided.guard((false, AbstractCond::True), ())
    });
    assert_eq!(holds, Some(()));
    let refused = Guided::run(&mut inner, &facts, |guided| {
        guided.guard((false, AbstractCond::Unknown), ())
    });
    assert_eq!(refused, None);
}

#[test]
fn choose_the_abstract_half_decides_runs_one_arm_only() {
    let mut inner = concrete();
    let facts = Facts::unsolved(Default::default());
    let then_runs = Cell::new(0_u32);
    let otherwise_runs = Cell::new(0_u32);
    let word = Guided::run(&mut inner, &facts, |guided| {
        guided.choose(
            (true, AbstractCond::False),
            |guided| {
                then_runs.set(then_runs.get() + 1);
                guided.constant(1)
            },
            |guided| {
                otherwise_runs.set(otherwise_runs.get() + 1);
                guided.constant(2)
            },
        )
    });
    assert_eq!(then_runs.get(), 0);
    assert_eq!(otherwise_runs.get(), 1);
    assert_eq!(word.0, 2);
}

/// A register of the number `number`, as the abstract frame holds a constant register.
fn number_slot(number: f64) -> Slot {
    let (value, ty) = constant_word(Constant::untyped(Value::number(number)));
    Slot { value, ty }
}

#[test]
fn an_int32_add_of_two_slots_writes_the_slot_of_their_sum() {
    // Exact int32 inputs specialize this row to an unboxed integer result.
    assert_sum(2.0, 3.0, 5);
    assert_sum(-2.0, -3.0, u64::from((-5_i32) as u32));
}

#[test]
fn a_binary64_add_of_two_slots_preserves_the_result_bits() {
    assert_sum(2.5, 2.5, 5.0_f64.to_bits());
}

fn assert_sum(left: f64, right: f64, expected: u64) {
    let mut inner = AbstractFrame::new(3, Slot::ANY);
    inner.slots[0] = number_slot(left);
    inner.slots[1] = number_slot(right);
    let mut frame = GuidedFrame::new(&mut inner, 3, |source, reg| match reg.index() {
        i @ 0..=1 => source.slots[i],
        _ => Slot::UNSET,
    });
    let mut stage = Abstract::default();
    let facts = Facts::unsolved(Default::default());
    let add = WideInstruction::new(Op::NumericAdd, 2, 0, 1, 0);
    Guided::run(&mut stage, &facts, |guided| {
        let operation: Operation<_, _> =
            Operation::decode(add, DecodeContext::EMPTY).expect("the add decodes");
        step(guided, &mut frame, operation)
    });
    let sum = frame.slot(Register::from_raw(2)).value.word;
    assert_eq!(sum.as_constant(), Some(expected));
    assert_eq!(sum, inner.slots[2].value.word);
}

#[test]
fn a_guard_the_slots_decide_never_reaches_the_inner_stage() {
    // The inner register holds 3 and the slot 2: the inner half would refuse `== 2`, the slot proves
    // it holds, so the inner guard is never asked.
    let mut inner = AbstractFrame::new(1, Slot::ANY);
    inner.slots[0] = number_slot(3.0);
    let mut frame = GuidedFrame::new(&mut inner, 1, |_, _| number_slot(2.0));
    let mut stage = Abstract::default();
    let facts = Facts::unsolved(Default::default());
    let decided = Guided::run(&mut stage, &facts, |guided| {
        let word = frame.read(guided, Register::from_raw(0));
        let holds = guided.eq_imm(word, 2_u32);
        guided.guard(holds, ())
    });
    assert_eq!(decided, Some(()));
    // Without the slot's proof the inner half decides alone, and it refuses.
    let mut frame = GuidedFrame::new(&mut inner, 1, |_, _| Slot::ANY);
    let undecided = Guided::run(&mut stage, &facts, |guided| {
        let word = frame.read(guided, Register::from_raw(0));
        let holds = guided.eq_imm(word, 2_u32);
        guided.guard(holds, ())
    });
    assert_eq!(undecided, None);
}

#[test]
fn guided_facts_only_visit_demanded_registers() {
    let mut visits = Cell::new(0);
    let frame = GuidedFrame::new(&mut visits, usize::from(u16::MAX), |visits, reg| {
        visits.set(visits.get() + 1);
        number_slot(f64::from(reg.raw()))
    });
    assert_eq!(frame.inner.get(), 0);
    assert_eq!(frame.slot(Register::from_raw(60000)), number_slot(60000.0));
    assert_eq!(frame.slot(Register::from_raw(u16::MAX)), Slot::ANY);
    assert_eq!(frame.inner.get(), 1);
}

#[test]
fn later_reads_see_each_destination_and_its_overwrites() {
    let mut inner = AbstractFrame::new(3, Slot::ANY);
    inner.slots.fill(number_slot(4.0));
    let mut frame = GuidedFrame::new(&mut inner, 3, |_, reg| number_slot(f64::from(reg.raw())));
    let facts = Facts::unsolved(Default::default());
    Guided::run(&mut Abstract::default(), &facts, |guided| {
        frame.move_register(guided, Register::from_raw(1), Register::from_raw(0));
        frame.move_register(guided, Register::from_raw(0), Register::from_raw(2));
        frame.move_register(guided, Register::from_raw(2), Register::from_raw(1));
        frame.move_register(guided, Register::from_raw(1), Register::from_raw(0));
    });
    assert_eq!(frame.slot(Register::from_raw(0)), number_slot(2.0));
    assert_eq!(frame.slot(Register::from_raw(1)), number_slot(2.0));
    assert_eq!(frame.slot(Register::from_raw(2)), number_slot(0.0));
}

#[test]
fn lazy_numeric_inputs_can_read_the_same_facts_as_the_conversion() {
    use quench_runtime::bytecode::Operand;
    use quench_runtime::staged::ArithFrame;

    // Like AOT homes, the input function queries the facts that the guided row updates.
    thread_local! {
        static FACTS: Facts = Facts::unsolved(Default::default());
    }
    let mut inner = AbstractFrame::new(2, Slot::ANY);
    inner.slots[0] = number_slot(2.0);
    inner.slots[1] = number_slot(2.5);
    let mut frame = GuidedFrame::new(&mut inner, 2, |inner, register| {
        let slot = inner.slots[register.index()];
        FACTS.with(|facts| {
            Guided::run(&mut concrete(), facts, |stage| {
                stage.constant(0);
            });
        });
        slot
    });
    FACTS.with(|facts| {
        Guided::run(&mut Abstract::default(), facts, |stage| {
            let input = |raw| Operand::register(Register::from_raw(raw));
            assert!(frame.number_operand(stage, input(0), ()).is_some());
            assert!(frame.int32_operand(stage, input(1), ()).is_some());
        });
    });
}
