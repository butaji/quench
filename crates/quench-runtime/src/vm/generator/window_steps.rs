//! A generator the lane runs as an activation over its suspended frame's register file
//! (`FrameRecord`): the record keeps the frame while the activation runs, so a resume
//! makes no `Box<Frame>` and copies no register, and a yield suspends the frame in place.
use super::super::activation::{FrameRecord, Gen, generator_state};
use super::*;
use crate::vm::dispatch_frame::{FrameHandle, Live};

impl Vm {
    /// Whether the lane resumes `frame`, suspended by a function of `code`, over its register
    /// file, and whether its window carries an environment after the registers: a frame of the
    /// active program whose function lays out as its registers or with an environment window
    /// (`CallPlan::suspended_registers`, `CallPlan::suspended_environment`).
    pub fn window_layout(&self, frame: &FrameRecord, code: &ResidualProgram) -> Option<bool> {
        let plan = code.function_get(frame.function as usize)?.call_plan(code);
        (frame.program == self.active.program
            && (plan.suspended_registers || plan.suspended_environment))
            .then_some(plan.suspended_environment)
    }

    /// The receiver a window over `frame`'s record runs with, resumed under the environment
    /// `parent`: the frame's own, or an arrow's lexical `this`, which a `super()` since the frame
    /// suspended may have initialized. `None` where it is still uninitialized, which only the
    /// general path's dead-zone check raises from.
    pub fn window_this(
        &self,
        body: &crate::bytecode::Function,
        this: Value,
        parent: Value,
    ) -> Option<Value> {
        if !body.kind.is_arrow() {
            return Some(this);
        }
        match self.captured_lexical_this(parent) {
            Some(lexical) => (!lexical.is_deleted()).then_some(lexical),
            None => Some(this),
        }
    }

    /// Starts a windowed run of `generator`, admitted with its suspended frame and the register that
    /// takes `sent` (`GeneratorRecord::suspended_frame`): the frame stays in its record, `sent` is the
    /// value the suspending `yield` evaluates to, and the native activation roots the generator while
    /// the run lasts. `record` is `generator`'s, which its cell keeps boxed while the generator lives.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn resume_generator_window(
        &mut self,
        (generator, record): (Value, *mut GeneratorRecord),
        suspended: Gen<generator_state::Suspended>,
        method: Value,
        sent: Value,
        depth: usize,
    ) {
        // SAFETY: the caller's; nothing since its lookup freed the generator or ran its frame.
        let windowed = unsafe { (*record).resume_suspended_window(suspended) };
        let (frame, _) = windowed.window();
        // SAFETY: the record's frame is boxed, and the token proves the record parked it.
        unsafe { (*frame).resuming_generator = record };
        self.enter_windowed(windowed.window(), sent);
        // The frames the lane's activations become sit below the generator's.
        self.push_host_frame(
            method,
            generator,
            self.frames.len() + depth,
            super::super::activation::NativeCallBoundary::Opaque,
        );
    }

    /// Enters the suspended frame a windowed run resumes, which its owner handed over running
    /// (`resume_windowed`) with the register that takes `sent`: its dead registers settle and the
    /// register receives the value. Every windowed resumption, a generator step's and a job's
    /// (`resume_job_window`), enters its frame here. The frame's address.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn enter_windowed(
        &mut self,
        (frame, resume_register): (*mut FrameRecord, Option<Register>),
        sent: Value,
    ) -> *mut FrameRecord {
        let epoch = self.heap.collection_epoch();
        // SAFETY: the owner keeps the box, which nothing moves or drops until the run ends.
        let record = unsafe { &mut *frame };
        record.settle_registers(epoch);
        record.receive(resume_register, sent);
        frame
    }

    /// Ends the windowed run of `generator` over `frame`, its suspended frame's record (the
    /// activation's, `ScriptActivation::record`), at a `yield` that resumes at `pc`, whose
    /// value goes to `destination` when it resumes: the frame is suspended where it stands, its
    /// live registers noted, and takes back the iterators its loops pushed on the lane stack for
    /// the activation at `depth`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn suspend_generator_window(
        &mut self,
        (generator, frame): (Value, *mut FrameRecord),
        pc: usize,
        destination: crate::bytecode::Register,
        value: Value,
        depth: usize,
    ) {
        self.pop_host_frame();
        // SAFETY: the generator's record keeps the frame its activation runs over boxed, and
        // parking reads the lane stack, not the record.
        let frame = unsafe { &mut *frame };
        self.park_frame(frame, pc, depth);
        let record = frame.resuming_generator;
        // The parked registers are the generator's edges again, written in place: its barrier.
        self.heap.write_barrier(generator);
        debug_assert!(
            self.generator_record_mut(generator)
                .is_some_and(|found| std::ptr::eq(found, record))
        );
        // SAFETY: the record that resumed the window (`resume_generator_window`), boxed in the
        // generator's cell, which the native activation popped above rooted for the run.
        unsafe { (*record).park_windowed(Resumption::Yield(value), Some(destination), false) };
    }

    /// Parks the frame of the windowed run `record` holds, in place, at `pc`, with what it
    /// receives next going to `destination` and the iterators the activation at `depth`
    /// pushed taken back: suspended at `completion`, or busy (`busy`) where an async
    /// generator awaits.
    pub(in crate::vm) fn park_windowed_record(
        &mut self,
        record: *mut GeneratorRecord,
        (pc, destination, depth): (usize, crate::bytecode::Register, usize),
        completion: Resumption,
        busy: bool,
    ) {
        // SAFETY: the generator's cell keeps its record boxed, and parking the frame frees no cell.
        let record = unsafe { &mut *record };
        let frame = record
            .windowed_frame_mut()
            .expect("a windowed stop belongs to a windowed generator");
        // SAFETY: the record keeps the frame boxed; parking reads the lane stack, not the record.
        self.park_frame(unsafe { &mut *std::ptr::from_mut(frame) }, pc, depth);
        record.park_windowed(completion, Some(destination), busy);
    }

    /// The generator record of `generator`. A record is boxed once at creation and freed only by
    /// a collection, so the last one found is reused while no collection ran since
    /// (`LaneStack::last_generator`): a step looks its generator up several times, and a
    /// delegation alternates between two.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn generator_record_mut(&mut self, generator: Value) -> Option<&mut GeneratorRecord> {
        let (last, epoch, record) = self.lane_stack.last_generator[0];
        if last == generator && epoch == self.heap.collection_epoch() {
            // The record's frame is the generator's edges: a write to it passes its barrier.
            self.heap.write_barrier(generator);
            // SAFETY: the record is boxed, never replaced, and freed only by a collection.
            return Some(unsafe { &mut *record });
        }
        self.looked_up_generator_record(generator)
    }

    /// `generator_record_mut` of a generator other than the last one found: the one before it,
    /// or looked up in the heap, made the last.
    #[inline(never)]
    fn looked_up_generator_record(&mut self, generator: Value) -> Option<&mut GeneratorRecord> {
        let epoch = self.heap.collection_epoch();
        let [last, previous] = self.lane_stack.last_generator;
        let record: *mut GeneratorRecord = if (previous.0, previous.1) == (generator, epoch) {
            previous.2
        } else {
            std::ptr::from_mut(self.heap.iterator_generator_mut(generator)?)
        };
        self.lane_stack.last_generator = [(generator, epoch, record), last];
        // SAFETY: just found in the live heap.
        Some(unsafe { &mut *record })
    }

    /// Suspends the frame of a windowed run at `pc`: the environment window closed, its dead
    /// registers noted, and the iterators and `with` objects the activation at `depth` holds
    /// taken back.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn park_frame(&mut self, frame: &mut FrameRecord, pc: usize, depth: usize) {
        frame.close_environment_window();
        if !frame.suspended_live_at(pc) {
            self.note_suspension_registers(frame, pc);
        }
        self.lane_stack.take_with_objects(depth, frame);
        self.lane_stack
            .take_iterators(depth, &mut frame.active_iterators);
        frame.suspend_at(pc, self.heap.collection_epoch());
    }

    /// `suspension_registers` of `frame` at `pc`, kept on the record (`suspension_live`) for
    /// each next suspension there: a generator or async body suspends at the same few points
    /// over and over, and its function's code stays while the frame lives.
    #[inline(never)]
    fn note_suspension_registers(&self, frame: &mut FrameRecord, pc: usize) {
        let (live, _) = self.suspension_registers(frame.program, frame.function, pc);
        frame.note_suspension_live(pc, live);
    }

    /// Ends the windowed run of `generator` at its return: it completes, dropping its frame.
    pub fn finish_generator_window(&mut self, generator: Value) {
        self.pop_host_frame();
        if let Some(record) = self.generator_record_mut(generator) {
            record.complete();
        }
    }

    /// The frame of `generator`'s windowed run, for the general loop to continue in where the
    /// lane's activations become frames: pushed with the iterators its loops pushed since the
    /// lane resumed it (`iterators`).
    pub fn push_generator_window_frame(
        &mut self,
        generator: Value,
        iterators: impl Iterator<Item = ActiveIterator>,
        with_objects: impl Iterator<Item = Value>,
    ) -> FrameHandle<Live> {
        let frame = self
            .generator_record_mut(generator)
            .and_then(GeneratorRecord::take_windowed)
            .expect("a windowed generator's activation materializes");
        self.push_resumed_frame(frame, iterators, with_objects)
    }

    /// The frame of a windowed run's record, made a VM frame on the frame stack with the
    /// iterators the lane's loops pushed and the `with` objects its scope chain holds since the
    /// lane resumed it.
    pub(in crate::vm) fn push_resumed_frame(
        &mut self,
        mut frame: Box<FrameRecord>,
        iterators: impl Iterator<Item = ActiveIterator>,
        with_objects: impl Iterator<Item = Value>,
    ) -> FrameHandle<Live> {
        frame.close_environment_window();
        let mut frame = frame.into_frame(self.with_stack.len(), self.enter_region());
        frame.with_objects.extend(with_objects);
        frame.active_iterators.extend(iterators);
        self.activate_frame(&mut frame);
        self.push_frame(frame)
    }

    /// The `value` and `done` of `result` where it is an iterator result this realm made
    /// (`iterator_result`) whose fields are still its own data slots, `done` a Boolean: a
    /// delegate step's result, which no code has seen. `None` for any other object, whose
    /// fields `[[Get]]` reads.
    pub fn own_iterator_result_parts(&self, result: Value) -> Option<(Value, bool)> {
        let (prototype, header) = self.shape.iterator_result_header?;
        let object = self.heap.object_record(result)?;
        if object.shape() != header.shape() || object.proto() != prototype {
            return None;
        }
        let value = self
            .heap
            .property_get(object, crate::vm::iterators::ITERATOR_RESULT_VALUE_SLOT)?;
        Some((
            value,
            self.heap
                .property_get(object, crate::vm::iterators::ITERATOR_RESULT_DONE_SLOT)?
                .as_bool()?,
        ))
    }

    /// The iterator result of a generator step that stopped with `value`: the reused object a step
    /// whose `done` and `value` reads alone observe it shares (`reused_iterator_result`), or a
    /// fresh one.
    pub fn generator_step_result(
        &mut self,
        value: Value,
        done: bool,
        reuses_result: bool,
    ) -> Value {
        if reuses_result {
            self.reused_iterator_result(value, done)
        } else {
            self.iterator_result(value, done)
                .expect("an iterator result allocates")
        }
    }
}
