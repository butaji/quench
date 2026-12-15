//! Protocol misses of iterator and generator steps (`protocol_family::ITERATION`): the iteration
//! row (`staged::call_iteration::step_iteration_of`) over the lane, whose frame steps an array,
//! String, Map or Set iterator in place (`Vm::step_in_place`); any other step, a generator's
//! among them, takes the general step.

use quench_runtime::staged::Arenas;
use super::super::*;
use quench_runtime::staged::call_iteration::{
    InPlace, IterationFrame, StepAtoms, StepReads, StepSite, step_iteration_of,
};
use quench_runtime::vm::iterators::InPlaceStep;

/// A plain iterator step.
pub(crate) const STEP: u8 = 0;
/// A for-of step over an array whose values the loop reads emitted.
pub(crate) const READS_EMITTED: u8 = 1;
/// A for-of step over an array whose values the loop reads threaded.
pub(crate) const READS_THREADED: u8 = 2;
/// A destructuring step.
pub(crate) const BINDING: u8 = 3;

/// The miss body of a record of this family with static parameters `parameters`
/// (`protocol_row!(OP, ACC, { protocol_family::ITERATION | parameters })`).
pub(crate) const fn iteration_miss_of(parameters: u8) -> LaneRow {
    match parameters {
        READS_EMITTED => lane_row!(iteration_step_miss::<READS_EMITTED>; READS_EMITTED),
        READS_THREADED => lane_row!(iteration_step_miss::<READS_THREADED>; READS_THREADED),
        BINDING => lane_row!(iteration_step_miss::<BINDING>; BINDING),
        _ => lane_row!(general_step_in_lane),
    }
}

/// The step's records by `FORM`, offsets from its `Call` (`for_of_step_in_lane`,
/// `binding_step_in_lane`), which fold for each `FORM`: its `done` read, its `value` read, the pattern's done flag move
/// (a destructuring step's), the record it leaves at once done, and the one past its reads.
#[inline(always)]
fn step_records(form: u8) -> (usize, usize, Option<usize>, usize, usize) {
    match form {
        BINDING => (
            BINDING_DONE_READ,
            BINDING_VALUE_READ,
            Some(BINDING_DONE_MOVE),
            BINDING_DONE_TEST,
            BINDING_VALUE_READ + 1,
        ),
        READS_THREADED => step_reads_records(ForOfTest::Threaded),
        _ => step_reads_records(ForOfTest::Emitted),
    }
}

/// `step_records` of a for-of step of test form `form`.
#[inline(always)]
fn step_reads_records(form: ForOfTest) -> (usize, usize, Option<usize>, usize, usize) {
    (
        FOR_OF_DONE_READ,
        form.value_read(),
        None,
        form.exit(),
        form.records(),
    )
}

/// The lane's frame of the iteration row: the step's registers and record.
struct LaneIteration {
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    exit: usize,
    past: usize,
}

impl IterationFrame<Concrete<Arenas>> for LaneIteration {
    type Control = Ip;

    fn window(&mut self, _stage: &mut Concrete<Arenas>) -> u64 {
        self.r.0.expose_provenance() as u64
    }

    fn register(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> u64 {
        self.r.get(register).to_bits()
    }

    fn atoms(&mut self) -> StepAtoms {
        let atoms = &unsafe { vm(self.cx) }.atom.runtime;
        StepAtoms {
            done: u64::from(atoms.done.raw()),
            value: u64::from(atoms.value.raw()),
        }
    }

    fn step_in_place(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        method: u64,
        iterator: u64,
    ) -> Option<InPlace<u64>> {
        let vm = unsafe { vm(self.cx) };
        let step = match vm.step_in_place(Value::from_bits(iterator), Value::from_bits(method)) {
            InPlaceStep::Element(step) => step,
            InPlaceStep::Item(step) => {
                note_allocation(vm);
                step
            }
            InPlaceStep::Generator | InPlaceStep::Call => return None,
        };
        Some(step.map_or(InPlace::Finished, |value| InPlace::Yielded(value.to_bits())))
    }

    fn continues(&mut self, yielded: bool) -> Ip {
        // SAFETY: the view checked the step's records, which end before its last.
        unsafe { self.ip.add(if yielded { self.past } else { self.exit }) }
    }
}

/// The iteration step's records delivered and the record past them, or `None` where the general step takes it.
fn iteration_step(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried, form: u8) -> Option<Resumed> {
    let (done, value, flag, exit, past) = step_records(form);
    // SAFETY: the view checked the step's records (`iteration_step_in_lane`).
    let (done_read, value_read) = unsafe { (&*ip.add(done), &*ip.add(value)) };
    let reads = StepReads {
        done: Register::from_raw(done_read.a),
        value: Register::from_raw(value_read.a),
        flag: flag.map(|flag| Register::from_raw(unsafe { (*ip.add(flag)).a })),
    };
    let site = StepSite {
        method: Register::from_raw(i.b),
        iterator: Register::from_raw(i.c),
        done_atom: Atom::from_raw(done_read.imm()),
        value_atom: Atom::from_raw(value_read.imm()),
        reads,
    };
    let frame = &mut LaneIteration { cx, r, ip, exit, past };
    let next = step_iteration_of(&mut read_stage(cx), frame, site, ())?;
    Some(Resumed::At(r, next, Carried::script_in(cx, view)))
}

miss_projection! { @raw
    /// An iteration step of form `FORM` whose records read its `done` and `value`: the iteration row
    /// over the lane (`LaneIteration`), which delivers both into the reads' registers and goes on past
    /// them, or at the exit once done. Any other step takes the general step.
    #[inline(never)]
    fn iteration_step_miss<FORM: u8>(cx, r, ip, i, view)
        chain [ let Some(resumed) = iteration_step(cx, r, ip, i, view, FORM), else sibling!(general_step_in_lane); resume resumed ]
}