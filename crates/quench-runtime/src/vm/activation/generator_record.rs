//! A generator's lifecycle: where it is, and the continuation it can resume from.

use super::{AsyncGeneratorRequest, Resumption, Continuation, FrameRecord};
use crate::Value;
use crate::bytecode::Register;
use std::marker::PhantomData;
use crate::snapshot::{Reader, Snap, SnapshotError, SnapshotResult, Writer};
use std::collections::VecDeque;

/// Where a generator is in its life. The continuation rides in the variants that park one
/// (`Suspended`, `Windowed`, `Busy`), so a lane's step switches the state in place and the
/// continuation, frame box included, never moves.
#[derive(Clone, Debug)]
pub(crate) enum GeneratorLife {
    /// Not running and not finished: `next`, `return` and `throw` may resume it from its
    /// continuation, which is the start of the body or a `yield`.
    Suspended(Continuation),
    /// Running: its frame is on the VM stack, and (async) requests queue.
    Executing,
    /// Running as a lane activation whose window is the parked frame's register file, which
    /// stays here: a yield or an await stops it in place (`park_windowed`) and a
    /// materialization takes the frame (`take_windowed`).
    Windowed(Continuation),
    /// An async generator busy awaiting a `yield`'s value, a `return`'s, or inside its body,
    /// its continuation kept here: requests queue.
    Busy(Continuation),
    /// Not running and not finished, but with no frame to resume: a run left none, or an
    /// unstarted generator is being closed. Resuming it is an error.
    Frameless,
    /// Finished, but (async) awaiting the value of a `return`: requests queue, and the
    /// generator is completed again once the await settles.
    AwaitingReturn,
    /// Finished: every resumption completes at once.
    Completed,
}

/// The states a `GeneratorLife` is in, as types for `Gen`.
pub mod generator_state {
    /// `GeneratorLife::Suspended`: parked at a `yield`, with a frame to resume.
    pub struct Suspended;
    /// `GeneratorLife::Windowed`: running as a lane activation over the parked frame's registers.
    pub struct Windowed;
}

/// A proof that a generator record is in state `S`, carrying the frame window it stands for. Only the record's
/// transition functions mint one, after they check the stored state; a state's token is consumed by the transition
/// out of that state, so a stale or repeated transition does not compile.
pub struct Gen<S> {
    window: (*mut FrameRecord, Option<Register>),
    state: PhantomData<S>,
}

impl<S> Gen<S> {
    fn mint(window: (*mut FrameRecord, Option<Register>)) -> Self {
        Self {
            window,
            state: PhantomData,
        }
    }

    /// The frame's address and the register that takes the sent value, which the window runs over.
    pub fn window(&self) -> (*mut FrameRecord, Option<Register>) {
        self.window
    }
}

/// The snapshot's tags for the state a `GeneratorLife` projects to (`GeneratorRecord::parts`),
/// beside an optional continuation.
mod state_tag {
    pub(super) const SUSPENDED: u8 = 0;
    pub(super) const EXECUTING: u8 = 1;
    pub(super) const COMPLETED: u8 = 2;
    pub(super) const AWAITING_RETURN: u8 = 3;
}

#[quench_macros::test_visible]
#[derive(Clone, Debug)]
pub struct GeneratorRecord {
    pub(crate) life: GeneratorLife,
    pub realm: Value,
    pub(crate) requests: VecDeque<AsyncGeneratorRequest>,
}

impl GeneratorRecord {
    /// A generator about to run its body from `continuation`.
    #[quench_macros::test_visible]
    pub(crate) fn new(continuation: Continuation, realm: Value) -> Self {
        Self {
            life: GeneratorLife::Suspended(continuation),
            realm,
            requests: VecDeque::new(),
        }
    }

    /// A record from the snapshot's state and continuation, which must agree.
    pub(crate) fn from_parts(
        continuation: Option<Continuation>,
        realm: Value,
        state: u8,
        requests: VecDeque<AsyncGeneratorRequest>,
    ) -> Option<Self> {
        let life = match (state, continuation) {
            (state_tag::SUSPENDED, Some(continuation)) => GeneratorLife::Suspended(continuation),
            (state_tag::SUSPENDED, None) => GeneratorLife::Frameless,
            (state_tag::EXECUTING, Some(continuation)) => GeneratorLife::Busy(continuation),
            (state_tag::EXECUTING, None) => GeneratorLife::Executing,
            (state_tag::COMPLETED, None) => GeneratorLife::Completed,
            (state_tag::AWAITING_RETURN, None) => GeneratorLife::AwaitingReturn,
            _ => return None,
        };
        Some(Self {
            life,
            realm,
            requests,
        })
    }

    /// The state tag and parked continuation the snapshot writes.
    pub(crate) fn parts(&self) -> (Option<&Continuation>, u8) {
        match &self.life {
            GeneratorLife::Suspended(continuation) => (Some(continuation), state_tag::SUSPENDED),
            GeneratorLife::Frameless => (None, state_tag::SUSPENDED),
            GeneratorLife::Busy(continuation) => (Some(continuation), state_tag::EXECUTING),
            GeneratorLife::Executing | GeneratorLife::Windowed(_) => (None, state_tag::EXECUTING),
            GeneratorLife::AwaitingReturn => (None, state_tag::AWAITING_RETURN),
            GeneratorLife::Completed => (None, state_tag::COMPLETED),
        }
    }

    #[quench_macros::test_visible]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn is_executing(&self) -> bool {
        matches!(
            self.life,
            GeneratorLife::Executing
                | GeneratorLife::Windowed(_)
                | GeneratorLife::Busy(_)
                | GeneratorLife::AwaitingReturn
        )
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn is_completed(&self) -> bool {
        matches!(self.life, GeneratorLife::Completed)
    }

    /// Whether the parked continuation is one a run resumes from, suspended or busy, not a
    /// running window's.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn parks_resumable(&self) -> bool {
        matches!(
            self.life,
            GeneratorLife::Suspended(_) | GeneratorLife::Busy(_)
        )
    }

    /// The continuation parked in the record, suspended or busy.
    #[quench_macros::test_visible]
    pub(crate) fn continuation(&self) -> Option<&Continuation> {
        match &self.life {
            GeneratorLife::Suspended(continuation) | GeneratorLife::Busy(continuation) => {
                Some(continuation)
            }
            _ => None,
        }
    }

    pub(crate) fn continuation_mut(&mut self) -> Option<&mut Continuation> {
        match &mut self.life {
            GeneratorLife::Suspended(continuation) | GeneratorLife::Busy(continuation) => {
                Some(continuation)
            }
            _ => None,
        }
    }

    /// The continuation of a generator that is suspended, not busy.
    pub(crate) fn suspended_continuation(&self) -> Option<&Continuation> {
        match &self.life {
            GeneratorLife::Suspended(continuation) => Some(continuation),
            _ => None,
        }
    }

    /// The generator becomes `life`, and the continuation it parked is returned, if it parked one.
    fn take_parked(&mut self, life: GeneratorLife) -> Option<Continuation> {
        match std::mem::replace(&mut self.life, life) {
            GeneratorLife::Suspended(continuation)
            | GeneratorLife::Windowed(continuation)
            | GeneratorLife::Busy(continuation) => Some(continuation),
            _ => None,
        }
    }

    /// The parked continuation moves into the variant `wrap` builds, a life that parks nothing
    /// is left as it is.
    fn rewrap(&mut self, wrap: fn(Continuation) -> GeneratorLife) {
        self.life = match std::mem::replace(&mut self.life, GeneratorLife::Frameless) {
            GeneratorLife::Suspended(continuation)
            | GeneratorLife::Windowed(continuation)
            | GeneratorLife::Busy(continuation) => wrap(continuation),
            other => other,
        };
    }

    /// A run starts from the parked continuation, which it takes: the generator executes.
    /// `None`, leaving the generator as it was, when there is none.
    pub(crate) fn resume(&mut self) -> Option<Continuation> {
        if !self.parks_resumable() {
            return None;
        }
        self.take_parked(GeneratorLife::Executing)
    }

    /// A lane resumes a suspended generator, or an async generator parked at an `await`, as an
    /// activation over its register file: the continuation stays in the record, which runs
    /// `Windowed`. Its frame's address, which the box keeps while it lives, and the register
    /// that takes the sent value (`Continuation::begin_window`); `None`, leaving the generator
    /// as it was, when it holds no frame to resume.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn resume_windowed(&mut self) -> Option<(*mut FrameRecord, Option<Register>)> {
        if !self.parks_resumable() {
            return None;
        }
        let mut continuation = self.take_parked(GeneratorLife::Frameless)?;
        let window = continuation.begin_window();
        self.life = GeneratorLife::Windowed(continuation);
        Some(window)
    }

    /// The frame of a suspended generator, not busy, which a lane resumes over its register file
    /// (`resume_suspended_window`), with the register that takes the value the resume sends. The
    /// state is checked here, once: the token it mints proves it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn suspended_frame(&mut self) -> Option<Gen<generator_state::Suspended>> {
        match &mut self.life {
            GeneratorLife::Suspended(continuation) => {
                Some(Gen::mint(continuation.begin_window()))
            }
            _ => None,
        }
    }

    /// The suspended generator whose frame `suspended_frame` found resumes as a lane activation
    /// over its register file: the continuation stays in the record, which runs `Windowed`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn resume_suspended_window(
        &mut self,
        suspended: Gen<generator_state::Suspended>,
    ) -> Gen<generator_state::Windowed> {
        self.rewrap(GeneratorLife::Windowed);
        Gen::mint(suspended.window)
    }

    /// The frame of a windowed run, in place.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn windowed_frame_mut(&mut self) -> Option<&mut FrameRecord> {
        match &mut self.life {
            GeneratorLife::Windowed(continuation) => Some(&mut *continuation.frame),
            _ => None,
        }
    }

    /// A windowed run stops in place at `completion`, the value it receives next going to
    /// `resume_register`: suspended at a `yield`, or busy (`busy`) where an async generator
    /// awaits. Nothing changes where the generator runs no window.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn park_windowed(
        &mut self,
        completion: Resumption,
        resume_register: Option<crate::bytecode::Register>,
        busy: bool,
    ) {
        let GeneratorLife::Windowed(continuation) = &mut self.life else {
            return;
        };
        continuation.completion = completion;
        continuation.resume_register = resume_register;
        continuation.promise = Value::UNDEFINED;
        let wrap: fn(Continuation) -> GeneratorLife = if busy {
            GeneratorLife::Busy
        } else {
            GeneratorLife::Suspended
        };
        self.rewrap(wrap);
    }

    /// The frame of a windowed run, read in place: what `take_windowed` would give a
    /// materialization (`Vm::stack_sites_in_lane`).
    pub fn windowed_frame(&self) -> Option<&FrameRecord> {
        match &self.life {
            GeneratorLife::Windowed(continuation) => Some(&*continuation.frame),
            _ => None,
        }
    }

    /// The frame of a windowed run, taken: the generator executes without one (a yield
    /// suspends it again, a materialization makes its frame, a completion drops it).
    pub(crate) fn take_windowed(&mut self) -> Option<Box<FrameRecord>> {
        if !matches!(self.life, GeneratorLife::Windowed(_)) {
            return None;
        }
        self.take_parked(GeneratorLife::Executing)
            .map(|continuation| continuation.frame)
    }

    /// The continuation of a suspended generator, taken without running it: it keeps no frame.
    #[quench_macros::test_visible]
    pub(crate) fn take_suspended(&mut self) -> Option<Continuation> {
        if !matches!(self.life, GeneratorLife::Suspended(_)) {
            return None;
        }
        self.take_parked(GeneratorLife::Frameless)
    }

    /// The end of a run that did not finish the generator and left no frame: executing leaves
    /// no frame, busy is suspended, a completed generator awaiting a return is completed
    /// again, and a completed one stays so.
    pub(crate) fn stop(&mut self) {
        self.life = match std::mem::replace(&mut self.life, GeneratorLife::Frameless) {
            GeneratorLife::Executing | GeneratorLife::Windowed(_) => GeneratorLife::Frameless,
            GeneratorLife::Busy(continuation) => GeneratorLife::Suspended(continuation),
            GeneratorLife::AwaitingReturn => GeneratorLife::Completed,
            other => other,
        };
    }

    /// A run yielded: the generator is suspended at `continuation`.
    pub(crate) fn suspend(&mut self, continuation: Continuation) {
        debug_assert!(matches!(
            self.life,
            GeneratorLife::Executing | GeneratorLife::Busy(_)
        ));
        self.life = GeneratorLife::Suspended(continuation);
    }

    /// An async generator awaits, a yielded value or inside its body: it is busy, its
    /// continuation kept here for the await's reaction to resume (`resume`).
    pub(crate) fn await_with(&mut self, continuation: Continuation) {
        debug_assert!(matches!(
            self.life,
            GeneratorLife::Executing | GeneratorLife::Busy(_)
        ));
        self.life = GeneratorLife::Busy(continuation);
    }

    /// An async `return` starts awaiting its value: the generator is busy until it settles,
    /// and keeps whether it had already completed and any continuation it holds.
    pub(crate) fn await_return(&mut self) {
        self.life = match std::mem::replace(&mut self.life, GeneratorLife::Frameless) {
            GeneratorLife::Completed => GeneratorLife::AwaitingReturn,
            GeneratorLife::Suspended(continuation) | GeneratorLife::Busy(continuation) => {
                GeneratorLife::Busy(continuation)
            }
            _ => GeneratorLife::Executing,
        };
    }

    /// The generator finished: it drops its continuation.
    pub(crate) fn complete(&mut self) {
        self.life = GeneratorLife::Completed;
    }

    /// `complete`, handing back the continuation it drops: a suspended or busy one, or a
    /// windowed run's, whose frame the run's end pools.
    pub(crate) fn complete_taking(&mut self) -> Option<Continuation> {
        self.take_parked(GeneratorLife::Completed)
    }

    /// The oldest queued async request, taken. A completed generator queues no more (each
    /// request then settles at once), so its queue's buffer goes with its last request rather
    /// than with the generator.
    pub(crate) fn next_request(&mut self) -> Option<AsyncGeneratorRequest> {
        let request = self.requests.pop_front();
        if self.requests.is_empty() && self.is_completed() {
            self.requests = VecDeque::new();
        }
        request
    }

    pub(crate) fn extend_roots(&self, out: &mut Vec<Value>) {
        out.push(self.realm);
        if let Some(continuation) = self.continuation() {
            continuation.extend_roots(out);
        }
        // A windowed run's completion is stale: only its frame is live.
        if let GeneratorLife::Windowed(continuation) = &self.life {
            continuation.frame.extend_roots(out);
        }
        out.extend(
            self.requests
                .iter()
                .flat_map(|request| [request.promise, request.value]),
        );
    }
}

impl Snap for GeneratorRecord {
    fn snap(&self, writer: &mut Writer) -> SnapshotResult<()> {
        let (continuation, state) = self.parts();
        writer.bool(continuation.is_some());
        continuation.map_or(Ok(()), |continuation| continuation.snap(writer))?;
        self.realm.snap(writer)?;
        writer.u8(state);
        self.requests.snap(writer)
    }
    fn unsnap(reader: &mut Reader<'_>) -> SnapshotResult<Self> {
        let continuation = Snap::unsnap(reader)?;
        let realm = Snap::unsnap(reader)?;
        let state = reader.u8()?;
        if state > state_tag::AWAITING_RETURN {
            return Err(SnapshotError("invalid snapshot generator_state".into()));
        }
        let requests = Snap::unsnap(reader)?;
        Self::from_parts(continuation, realm, state, requests)
            .ok_or_else(|| SnapshotError("generator state disagrees with its continuation".into()))
    }
}
