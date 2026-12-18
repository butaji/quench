//! Protocol misses of iterator and generator steps (`protocol_family::ITERATION`): the iteration
//! row (`staged::call_iteration::step_iteration_of`) over the lane, whose frame steps an array,
//! String, Map or Set iterator in place (`Vm::step_in_place`); a for-of step of a generator resumes
//! it as an activation whose yield writes the step's reads (`Completion::StepReads`); any other
//! step takes the general step.

use quench_runtime::staged::Arenas;
use super::super::*;
use quench_runtime::staged::call_iteration::{
    InPlace, IterationFrame, StepAtoms, StepReads, StepSite, step_iteration_of,
};
use quench_runtime::vm::iterators::InPlaceStep;

miss_table! { fn iteration_miss_of {
    /// A for-of step over an array whose values the loop reads emitted.
    READS_EMITTED = 1 => lane_row!(iteration_step_miss::<READS_EMITTED>; READS_EMITTED),
    /// A for-of step over an array whose values the loop reads threaded.
    READS_THREADED = 2 => lane_row!(iteration_step_miss::<READS_THREADED>; READS_THREADED),
    /// A destructuring step.
    BINDING = 3 => lane_row!(iteration_step_miss::<BINDING>; BINDING),
} }

/// The step's records by `FORM`, offsets from its `Call` (`for_of_step_in_lane`,
/// `binding_step_in_lane`), which fold for each `FORM`: its `done` read, its `value` read, the pattern's done flag move
/// (a destructuring step's), the record it leaves at once done, and the one past its reads.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn step_reads_records(form: ForOfTest) -> (usize, usize, Option<usize>, usize, usize) {
    (
        FOR_OF_DONE_READ,
        form.value_read(),
        None,
        form.exit(),
        form.records(),
    )
}

/// The lane's frame of the iteration row: the step's registers and record, and whether the step
/// it was asked for is a generator's (`InPlaceStep::Generator`), which the row leaves to the lane.
struct LaneIteration {
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    exit: usize,
    past: usize,
    generator: bool,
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
            InPlaceStep::Generator => {
                self.generator = true;
                return None;
            }
            InPlaceStep::Call => return None,
        };
        Some(step.map_or(InPlace::Finished, |value| InPlace::Yielded(value.to_bits())))
    }

    fn continues(&mut self, yielded: bool) -> Ip {
        // SAFETY: the view checked the step's records, which end before its last.
        unsafe { self.ip.add(if yielded { self.past } else { self.exit }) }
    }
}

/// The test a for-of step of form `form` reads its `done` with, or `None` for a destructuring step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn for_of_test(form: u8) -> Option<ForOfTest> {
    match form {
        READS_EMITTED => Some(ForOfTest::Emitted),
        READS_THREADED => Some(ForOfTest::Threaded),
        _ => None,
    }
}

/// Fast path for array values `for..of` / destructuring steps whose `done`/`value` reads match
/// the realm atoms: skips `step_iteration_of` and `step_in_place` when `array_values_next` yields directly.
#[inline]
fn try_array_values_step(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    reads: StepReads,
    (done_atom, value_atom): (u32, u32),
    past: usize,
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    let atoms = &vm.atom.runtime;
    if done_atom != atoms.done.raw() || value_atom != atoms.value.raw() {
        return None;
    }
    let iterator = r.get(Register::from_raw(i.c));
    let method = r.get(Register::from_raw(i.b));
    let element = vm.array_values_next(iterator, method)?;
    quench_runtime::staged::call_iteration::concrete_step_yielded(r.0, reads, element);
    // SAFETY: the view checked the step's records (`iteration_step_in_lane`).
    Some(Resumed::At(r, unsafe { ip.add(past) }, Carried::script_in(cx, view)))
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
    if let Some(resumed) = try_array_values_step(
        cx,
        r,
        ip,
        i,
        view,
        reads,
        (done_read.imm(), value_read.imm()),
        past,
    ) {
        return Some(resumed);
    }
    let site = StepSite {
        method: Register::from_raw(i.b),
        iterator: Register::from_raw(i.c),
        done_atom: Atom::from_raw(done_read.imm()),
        value_atom: Atom::from_raw(value_read.imm()),
        reads,
    };
    let frame = &mut LaneIteration { cx, r, ip, exit, past, generator: false };
    if let Some(next) = step_iteration_of(&mut read_stage(cx), frame, site, ()) {
        return Some(Resumed::At(r, next, Carried::script_in(cx, view)));
    }
    // A for-of step of a generator that is not running (the row's reads proven, `steps_as_generator`
    // decided by `step_in_place`): the generator resumes as an activation of this lane, and its
    // yield or return writes the step's `done` and `value` reads and goes on past them.
    // Only from a frame's own run: resumed beside a frameless caller activation, a later materialization of
    // the pair loses the caller's iterator (prettier-wtb's AstPath.findAncestor early return; open, TOD-2838).
    let test = for_of_test(form).filter(|_| frame.generator && unsafe { (*cx).registers }.env().is_deleted())?;
    if !unsafe { hosts_script_calls_in_lane(cx) } {
        return None;
    }
    generator_windows::resume_generator_in_lane(
        cx,
        r,
        ip,
        r.get(site.iterator),
        r.get(site.method),
        Value::UNDEFINED,
        (Completion::StepReads(test), lane_frames::SidePayload::None, body_calls::Entering::Resumes),
    )
}

miss_projection! { @raw
    /// An iteration step of form `FORM` whose records read its `done` and `value`: the iteration row
    /// over the lane (`LaneIteration`), which delivers both into the reads' registers and goes on past
    /// them, or at the exit once done. Any other step takes the general step.
    #[inline(never)]
    fn iteration_step_miss<FORM: u8>(cx, r, ip, i, view)
        chain [ let Some(resumed) = iteration_step(cx, r, ip, i, view, FORM), else sibling!(general_step_in_lane); resume resumed ]
}