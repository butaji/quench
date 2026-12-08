//! Protocol misses of iterator and generator steps (`protocol_family::ITERATION`).

use super::super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_iteration::{
    IterationBody, IterationSite, StepAtoms, StepReads, Stepped, step_iteration_reads_of,
};
use quench_runtime::vm::iterators::InPlaceStep;

/// A plain iterator step (the general step).
pub(crate) const STEP: u8 = 0;
/// A for-of step whose values the loop reads emitted (`iterator_step_reads_miss::<false>`).
pub(crate) const READS_EMITTED: u8 = 1;
/// A for-of step whose values the loop reads threaded (`iterator_step_reads_miss::<true>`).
pub(crate) const READS_THREADED: u8 = 2;
/// A destructuring step (`iterator_step_binding_miss`).
pub(crate) const BINDING: u8 = 3;

/// The body that completes an iteration record (`protocol_miss`), as each step above names it.
pub(crate) const fn iteration_miss_of(parameters: u8) -> Handler {
    match parameters {
        READS_EMITTED => iterator_step_reads_miss::<false> as Handler,
        READS_THREADED => iterator_step_reads_miss::<true>,
        BINDING => iterator_step_binding_miss,
        _ => general_step_in_lane,
    }
}

/// The lane's in-place body of an iteration step (`Vm::step_in_place`): an array's values step
/// allocates nothing, a String, Map or Set step may allocate its value, and a for-of step's
/// generator resumes as an activation over its window (`entry`), whose yield or return gives the
/// step's reads (`Completion::StepReads`). Any other step declines to the general step, which makes
/// its call.
struct LaneIteration {
    cx: *mut LaneContext,
    entry: Option<StepEntry>,
    entered: Option<(Registers, Ip)>,
}

/// Where a for-of step's generator activation returns to: the step's record `ip` of the running
/// registers `r`, whose reads the loop makes in form `form`.
#[derive(Clone, Copy)]
struct StepEntry {
    r: Registers,
    ip: Ip,
    form: ForOfTest,
}

impl IterationBody<Concrete> for LaneIteration {
    fn step_in_place(
        &mut self,
        _stage: &mut Concrete,
        iterator: u64,
        method: u64,
        _miss: (),
    ) -> Option<Stepped<u64>> {
        let vm = unsafe { vm(self.cx) };
        let (iterator, method) = (Value::from_bits(iterator), Value::from_bits(method));
        let step = match vm.step_in_place(iterator, method) {
            InPlaceStep::Element(step) => step,
            InPlaceStep::Item(step) => {
                note_allocation(vm);
                step
            }
            InPlaceStep::Generator => return self.resume_generator(iterator, method),
            InPlaceStep::Call => return None,
        };
        Some(step.map_or(Stepped::Finished, |value| Stepped::Yielded(value.to_bits())))
    }
}

impl LaneIteration {
    /// The for-of step's generator `iterator`, resumed by `method` as an activation of the lane.
    fn resume_generator(&mut self, iterator: Value, method: Value) -> Option<Stepped<u64>> {
        let StepEntry { r, ip, form } = self.entry?;
        if !unsafe { (*self.cx).script_calls } {
            return None;
        }
        let completion = (Completion::StepReads(form), super::super::lane_frames::SidePayload::None);
        self.entered = Some(generator_windows::resume_generator_in_lane(
            self.cx,
            r,
            ip,
            iterator,
            method,
            Value::UNDEFINED,
            completion,
        )?);
        Some(Stepped::Resumed)
    }
}

/// The iteration step of the `Call` record `i`, whose `done` and `value` reads are `done_read` and
/// `value_read`, delivered to `reads` (`step_iteration_reads_of`), with the activation it entered
/// (`Stepped::Resumed`) where its generator resumed from `entry`.
fn iteration_step_in_place(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    (done_read, value_read): (&LaneInstruction, &LaneInstruction),
    (reads, entry): (StepReads, Option<StepEntry>),
) -> Option<(Stepped<u64>, Option<(Registers, Ip)>)> {
    let vm = unsafe { vm(cx) };
    let atoms = StepAtoms {
        done: u64::from(vm.atom.runtime.done),
        value: u64::from(vm.atom.runtime.value),
    };
    let site = IterationSite {
        method: i.b,
        iterator: i.c,
        done_atom: done_read.imm(),
        value_atom: value_read.imm(),
        reads,
    };
    let registers = r.0.expose_provenance() as u64;
    let mut stage = Concrete::new(std::ptr::null());
    let mut body = LaneIteration { cx, entry, entered: None };
    let stepped = step_iteration_reads_of(&mut stage, &mut body, registers, site, atoms, ())?;
    Some((stepped, body.entered))
}

script_handler! {
    /// A for-of step (`for_of_step_in_lane`) over a plain array or a String, Map or Set iterator,
    /// made in place: its `done` and `value` go to the registers its reads write, and the lane goes on
    /// where they would, into the body or out of the loop. Any other step takes the general step.
    pub(crate) fn iterator_step_reads_miss<THREADED: bool>(cx, r, ip, i, view) {
        let form = if THREADED { ForOfTest::Threaded } else { ForOfTest::Emitted };
        // SAFETY: the view checked the step's records (`for_of_step_in_lane`).
        let (done_read, value_read) = unsafe { (&*ip.add(FOR_OF_DONE_READ), &*ip.add(form.value_read())) };
        let reads = StepReads { done: done_read.a, value: value_read.a, flag: None };
        let entry = StepEntry { r, ip, form };
        match iteration_step_in_place(cx, r, i, (done_read, value_read), (reads, Some(entry))) {
            // SAFETY: the step's records end at its `value` read, never the view's last.
            Some((Stepped::Yielded(_), _)) => next!(cx, r, unsafe { ip.add(form.records()) }, Carried::script_in(cx, view)),
            // The exit is its own record: the `Jump` or the threaded test of the `done` just written.
            Some((Stepped::Finished, _)) => next!(cx, r, unsafe { ip.add(form.exit()) }, Carried::script_in(cx, view)),
            Some((Stepped::Resumed, Some((registers, start)))) => resume!(cx, Resumed::At(registers, start, Carried::script(cx))),
            _ => sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view)),
        }
    }
}

script_handler! {
    /// A destructuring step (`binding_step_in_lane`) made in place as `iterator_step_reads_miss` makes a
    /// for-of step's: its `done` also goes to the pattern's done flag the record after its read moves
    /// it to, and the lane goes on past its `value` read, or to the test that leaves the step.
    pub(crate) fn iterator_step_binding_miss<>(cx, r, ip, i, view) {
        // SAFETY: the view checked the step's records (`binding_step_in_lane`).
        let (done_read, flag, value_read) =
            unsafe { (&*ip.add(BINDING_DONE_READ), &*ip.add(BINDING_DONE_MOVE), &*ip.add(BINDING_VALUE_READ)) };
        let reads = StepReads { done: done_read.a, value: value_read.a, flag: Some(flag.a) };
        match iteration_step_in_place(cx, r, i, (done_read, value_read), (reads, None)) {
            // SAFETY: the step's records end at its `value` read, never the view's last.
            Some((Stepped::Yielded(_), _)) => next!(cx, r, unsafe { ip.add(BINDING_VALUE_READ + 1) }, Carried::script_in(cx, view)),
            Some((Stepped::Finished, _)) => next!(cx, r, unsafe { ip.add(BINDING_DONE_TEST) }, Carried::script_in(cx, view)),
            _ => sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view)),
        }
    }
}
