//! A job's lane run: its window admitted over the suspended frame its owner keeps, the lane
//! driven over that window, and how the run ended (`JobEnd`).
use super::job_window::JobWindow;
use crate::dispatch_fast::body_calls::Entering;
use super::*;
use crate::dispatch_fast::generator_windows::{
    cached_window_plan, open_window_locals, store_window_plan,
};
use quench_runtime::stack::StackGuard;
use quench_runtime::vm::activation::{FrameRecord, JobResume, JobRoot};
use quench_runtime::vm::dispatch_frame::{ExecutingProgram, LaneStop};
use quench_runtime::vm::engine_types::WindowPlan;

/// The lane start of `job`'s run over `window`, whose root is the job: its function's dispatch class
/// decides whether the lane constructs script callees.
fn job_start<'a>(
    code: &'a ResidualProgram,
    job: JobRoot,
    window: &JobWindow,
    (pending, executing): (*mut Vec<PendingGeneralCall>, *mut ExecutingProgram),
    floor: *const std::sync::atomic::AtomicUsize,
) -> LaneStart<'a> {
    LaneStart {
        code,
        program: window.entry.program,
        root: LaneRoot::Job(job),
        registers: Registers(window.registers),
        base: window.base,
        this: window.entry.this,
        pending,
        executing,
        inline_calls: true,
        conditions: Admission::script_host_condition(true),
        script_constructs: code
            .function_get(window.entry.function as usize)
            .is_some_and(|function| {
                function.dispatch == quench_runtime::bytecode::DispatchClass::General
            }),
        floor,
    }
}

#[quench_macros::ext(DispatchFastJobRunVm)]
impl Vm {
    /// The window `job`'s activation runs over, once the lane admits the run, and the frame's
    /// owner has started it: the function lays out as a window (`window_layout`) and has a
    /// view, and the stack has room. `frame` is the suspended frame of `job`'s owner
    /// (`Vm::job_frame`), looked up by the caller. `None` changes nothing.
    fn admit_job(
        &mut self,
        code: &ResidualProgram,
        job: JobRoot,
        frame: *const FrameRecord,
        sent: Value,
    ) -> Option<JobWindow> {
        // `code` is the active program's (`run_lane_job`).
        if !self.admits_in_lane(self.active.program, code)
            || code.kind == quench_runtime::bytecode::ProgramKind::Wasm
        {
            return None;
        }
        // SAFETY: the owner holds the frame boxed, which nothing moves or drops before the resume
        // below: the caller looked it up with the job rooted and ran no collection since.
        let suspended = unsafe { &*frame };
        let (program, pc, function) = (suspended.program, suspended.pc, suspended.function);
        let cached = cached_window_plan(self, code, suspended)?;
        let this = self.window_this(
            code.function(function as usize),
            suspended.this(),
            cached.0.parent,
        )?;
        let stack = StackGuard::enter().ok()?;
        self.check_execution_interrupt().ok()?;
        let frame = self.resume_job_window(job, sent)?;
        // SAFETY: the owner keeps the frame, and so its registers, until the run ends.
        let entry = job_entry(&cached.0, (program, function), unsafe { &*frame }, this);
        let (locals, environment) = (cached.0.locals(), cached.0.environment);
        store_window_plan(frame, cached);
        if let Some(locals) = locals {
            open_window_locals(self, frame, locals);
        }
        Some(job_window_at(job, frame, entry, environment, pc, stack))
    }

    /// The lane run of `job`'s activation over `window`, which `admit_job` admitted, entered
    /// with `resume`, its general calls pending on `pending`, which it leaves empty. How the
    /// run ended (`job_end`).
    fn drive_job_window(
        &mut self,
        code: &ResidualProgram,
        job: JobRoot,
        window: JobWindow,
        resume: JobResume,
        pending: &mut Vec<PendingGeneralCall>,
    ) -> JobEnd {
        let mut executing = ExecutingProgram {
            id: window.entry.program,
            retained: None,
        };
        let caller_registers = self.active.registers;
        let entered = self.enter_lane_floor(code, window.entry.program);
        let start = job_start(
            code,
            job,
            &window,
            (std::ptr::from_mut(pending), &raw mut executing),
            entered.cell,
        );
        let conditions = start.conditions;
        let mut context = self.context_for_start(start);
        let ip = self.drive_lane(&mut context, entered, conditions, |cx| match resume {
            JobResume::Sends(_) => window.enter(cx, Entering::Resumes),
            JobResume::Throws(error) => window.enter_raising(cx, error),
        });
        let end = self.job_end(code, job, &context, ip, pending, executing);
        pending.clear();
        self.active.registers = caller_registers;
        end
    }

    /// How the lane run of `job`'s activation ended, which left the lane at the record `ip`: it
    /// returned or awaited in the lane, or its activations became frames, which the general
    /// loop finishes down to the bottom one.
    fn job_end(
        &mut self,
        code: &ResidualProgram,
        job: JobRoot,
        context: &LaneContext,
        ip: Ip,
        pending: &mut Vec<PendingGeneralCall>,
        executing: ExecutingProgram,
    ) -> JobEnd {
        if let Some(value) = self.lane.completion.take_native_returned() {
            self.finish_job_window(job);
            return JobEnd::Returned(value);
        }
        if let Some(value) = self.lane.completion.take_suspended() {
            if self.yielded_async_generator(job) {
                return JobEnd::Yielded(value);
            }
            return JobEnd::Suspended(value);
        }
        // A raise the lane settled left the job's root in place: no activation became a frame.
        if matches!(context.root, LaneRoot::Job(_))
            && let Some(error) = self.lane.completion.take_raised()
        {
            return JobEnd::Threw(error);
        }
        let frame = context.frame();
        // SAFETY: handlers only return records of the active view, which is the innermost
        // frame's, the lane's activations having become frames.
        self.frames[frame].pc = unsafe { pc_in_view(context.base, ip) };
        let raised = self.lane.completion.take_raised();
        JobEnd::Frames(self.run_frames_after_lane_exit(
            code,
            frame,
            pending,
            LaneStop { executing, raised },
        ))
    }
}

/// The entry of a job's window over `plan`'s view and the suspended `frame`, which runs with
/// `this` as its receiver: the frame's program and function (`program_function`) are read
/// before its resume.
fn job_entry(
    plan: &WindowPlan,
    (program, function): (ProgramId, u32),
    frame: &FrameRecord,
    this: Value,
) -> PreparedEntry {
    PreparedEntry {
        view: plan.view,
        env: plan.parent,
        capture: plan.capture,
        this,
        registers: frame.registers.len(),
        passed: 0,
        argc: 0,
        keeps: false,
        size: frame.registers.len(),
        program,
        function,
    }
}

/// The window of `job`'s activation over the registers of its resumed `frame`, entered at
/// record `pc` of `entry`'s view.
fn job_window_at(
    job: JobRoot,
    frame: *mut FrameRecord,
    entry: PreparedEntry,
    environment: bool,
    pc: usize,
    stack: StackGuard,
) -> JobWindow {
    // SAFETY: the owner keeps the frame, and so its registers, until the run ends.
    let record = unsafe { &mut *frame };
    let (receiver, registers) = (record.this().to_bits(), record.registers.as_mut_ptr());
    // SAFETY: the program store keeps a derived view alive with its program.
    let base = unsafe { (*entry.view).records() };
    let activation = job_activation(&entry, base, registers, job, receiver, environment, frame);
    JobWindow {
        frame,
        registers,
        base,
        pc,
        entry,
        activation,
        _stack: stack,
    }
}

/// The activation of `job`'s frame, the bottom of its lane run, over the window at `window` of
/// the function `entry` names, whose records start at `base`. No call record or caller state is
/// its own: it names the first record as its call and the window as its caller's registers,
/// which its return, the end of the run, restores and nothing reads.
fn job_activation(
    entry: &PreparedEntry,
    base: Ip,
    window: *mut Value,
    job: JobRoot,
    receiver: u64,
    environment: bool,
    record: *mut FrameRecord,
) -> Activation {
    let mut activation = Activation::of_parts(
        entry.function,
        base,
        base,
        Registers(window),
        entry.program,
        ActivationKind::Script(ScriptActivation {
            callee: job.object,
            argc: 0,
            completion: Completion::ResumesJob,
            forwards: false,
            kept: 0,
            environment,
            record,
        }),
    );
    activation.this = receiver;
    activation.window = window.addr();
    activation
}
