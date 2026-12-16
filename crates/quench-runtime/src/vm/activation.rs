use crate::bytecode::Register;
use super::program_store::ProgramId;
use crate::Value;
use quench_edge::LayoutId;

mod frame_cold;
pub mod frame_record;
mod generator_record;
mod suspension_live;
pub use frame_record::FrameRecord;
pub use frame_record::extend_this_env_roots;
#[quench_macros::test_visible]
#[cfg(any(test, feature = "test-support"))]
pub(in crate::vm) use frame_record::frames_made;
#[cfg(any(test, feature = "test-support"))]
pub(in crate::vm) use frame_record::note_frame_made;
pub use generator_record::{Gen, GeneratorRecord, generator_state};

/// The only state that crosses an activation boundary. The value is kept as a
/// child of the suspension's owner and is consumed by the resumer according
/// to its completion kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Resumption {
    GeneratorStart,
    Return(Value),
    Yield(Value),
    Await(Value),
}

/// What owns the suspended activation a lane resumes with no VM frame beneath it
/// (`JobRoot`): an async function's await state, or a generator's record, async or the native
/// `next` of a sync one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuspendKind {
    Generator,
    AsyncFunction,
    AsyncGenerator,
}

/// The root of a lane run that resumes a suspended activation (`Vm::run_lane_job`): the
/// object that owns its frame, the await state or the generator, and what kind it is.
#[derive(Clone, Copy, Debug)]
pub struct JobRoot {
    pub object: Value,
    pub kind: SuspendKind,
}

/// How a promise job or a request resumes the activation its owner suspended
/// (`Vm::run_job`).
#[derive(Debug)]
pub enum JobResume {
    /// With the value its `await` or `yield` evaluates to.
    Sends(Value),
    /// Throwing the error where it suspended, which a handler of its bytecode may catch.
    Throws(super::JsError),
}

impl JobResume {
    /// The value the resumed `await` or `yield` is sent: `undefined` for a throw, which sends none.
    pub fn sent(&self) -> Value {
        match self {
            Self::Sends(sent) => *sent,
            Self::Throws(_) => Value::UNDEFINED,
        }
    }
    /// The heap value it carries, which the run keeps alive.
    pub(crate) fn value(&self) -> Option<Value> {
        match self {
            Self::Sends(value) => Some(*value),
            Self::Throws(error) => error.thrown_value(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NativeActivation {
    pub callable: Value,
    /// What the activation runs on and keeps alive besides its callable: a windowed
    /// generator step's generator (`Vm::resume_generator_window`), `undefined` for others.
    pub receiver: Value,
    pub frame_depth: usize,
    pub boundary: NativeCallBoundary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NativeCallBoundary {
    Forward,
    Opaque,
}

/// The origin of an activation, including the identity exposed to JavaScript.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CallOrigin {
    Function(Value),
    DirectEval(Value),
    IndirectEval(Value),
    Internal,
    Constructor(Value),
}

/// The single completion mode of a pushed call. Cross-program restoration and
/// a caller's terminal-return flag are independent of the value this call yields.
pub enum CallCompletion {
    Value,
    Constructor(Value),
    /// [[Construct]] of a derived class constructor pushed in place (`Vm::try_inline_construct`,
    /// `Vm::inline_derived_construct_target`): the frame starts with `this` uninitialized and
    /// its `super(...)` binds it, so the call yields what `Vm::derived_construct_value` makes
    /// of the returned value and the frame's `this` as it retires: the returned object, else
    /// the binding, or the error a missing `super(...)` or a primitive result throws at the call.
    DerivedConstructor,
    Promise(crate::heap::RootId),
    Generator(super::generator::GeneratorResume),
    /// An async generator's request a lane ran in place (`CallCompletion::AsyncRequest`), whose
    /// promise the root keeps: the generator's frame stops at an `await`, a `yield`, a return or
    /// a throw and the request settles (`Vm::settle_materialized_request`), the call yielding the
    /// promise.
    AsyncRequest(crate::heap::RootId),
    /// A lane's array iteration whose callback became this frame: its return steps and
    /// finishes the iteration (`Vm::finish_array_step`), which yields the method's value.
    ArrayStep(Box<super::array_indexed::ArrayStepCall>),
    /// A store's setter the lane activated: the assignment yields the value stored, which
    /// the caller's register still holds, whatever the setter returns.
    Assigned,
    /// A proxy `get` or `set` trap the lane activated, whose result the access still owes the
    /// target's invariants (`Vm::trap_result_error`): a read yields what the trap returned, a
    /// store the value stored.
    Trapped(TrapCheck),
    /// A JavaScript call of an exported Wasm function whose frame the lane pushed
    /// (`dispatch_fast::lane_wasm_export_frame`): the frame returns its result encoded, which
    /// converts to its JavaScript value by the result's scalar type (`None`: no result,
    /// `undefined`); a trap leaving the frame becomes the `RuntimeError` the caller sees.
    WasmExport(Option<crate::WasmType>),
    /// A Wasm call of a JavaScript-backed import whose JavaScript callee the lane activated
    /// (`dispatch_fast::wasm_calls::lane_activate_js_import`): the frame's result takes its
    /// Wasm form by the import's result type (`None`: no result), ToWebAssemblyValue, which
    /// may run guest code or throw at the Wasm caller's call (`Vm::wasm_import_result`).
    ToWasm(Option<crate::WasmType>),
}

/// How a proxy trap's result is checked against its target: a read, a store, or a strict
/// store, which a falsish result also rejects with a `TypeError`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrapAccess {
    Read,
    Store,
    StrictStore,
}

/// What a proxy trap the lane activated owes its access once it returns (ECMA-262 10.5.8,
/// 10.5.9): the target and key the trap was called with, whose shape the lane's pre-check
/// found leaving the key unconstrained, which the trap's own effects may have changed.
#[derive(Clone, Copy)]
pub struct TrapCheck {
    pub target: Value,
    pub atom: crate::bytecode::Atom,
    pub access: TrapAccess,
    /// The target's layout id when the pre-check ran, for a key its layout alone answers
    /// (a name other than an array's `length`): the same layout after the trap answers as
    /// the pre-check did. 0, which no object's layout is, where the check is made again.
    pub layout: LayoutId,
}

impl CallCompletion {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn is_settling(&self) -> bool {
        matches!(self, Self::Promise(_))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn is_generator(&self) -> bool {
        matches!(self, Self::Generator(_))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn is_async_request(&self) -> bool {
        matches!(self, Self::AsyncRequest(_))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn take_async_request(&mut self) -> Option<crate::heap::RootId> {
        let Self::AsyncRequest(root) = *self else {
            return None;
        };
        *self = Self::Value;
        Some(root)
    }

    /// Whether the call's value is made on the general path from what the callee returns:
    /// an async callee's promise settles there, an array step's iteration finishes there.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn completes_on_general_path(&self) -> bool {
        matches!(
            self,
            Self::Promise(_) | Self::ArrayStep(_) | Self::Trapped(_) | Self::ToWasm(_)
        )
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn take_array_step(&mut self) -> Option<Box<super::array_indexed::ArrayStepCall>> {
        if !matches!(self, Self::ArrayStep(_)) {
            return None;
        }
        let Self::ArrayStep(step) = std::mem::replace(self, Self::Value) else {
            unreachable!()
        };
        Some(step)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn take_promise(&mut self) -> Option<crate::heap::RootId> {
        let Self::Promise(root) = self else {
            return None;
        };
        let root = *root;
        *self = Self::Value;
        Some(root)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn take_generator(&mut self) -> Option<super::generator::GeneratorResume> {
        if !self.is_generator() {
            return None;
        }
        let Self::Generator(resume) = std::mem::replace(self, Self::Value) else {
            unreachable!()
        };
        Some(resume)
    }
}

/// A pending constructor entry belongs only to its actual callee.
#[derive(Clone, Copy)]
pub struct ConstructionTarget {
    pub callee: Value,
    pub new_target: Value,
}

impl CallOrigin {
    pub fn constructed(self) -> Self {
        match self {
            Self::Function(value) | Self::Constructor(value) => Self::Constructor(value),
            other => other,
        }
    }

    pub(super) fn is_constructor(self) -> bool {
        matches!(self, Self::Constructor(_))
    }

    #[inline]
    pub fn user_function(id: u32, callable: Value) -> Self {
        if id == super::ROOT_FUNCTION_ID {
            Self::Internal
        } else {
            Self::Function(callable)
        }
    }

    pub fn callee(self) -> Option<Value> {
        match self {
            Self::Function(value)
            | Self::Constructor(value)
            | Self::DirectEval(value)
            | Self::IndirectEval(value) => Some(value),
            Self::Internal => None,
        }
    }

    pub(super) fn callable(self) -> Option<Value> {
        match self {
            Self::Function(value) | Self::Constructor(value) => Some(value),
            Self::DirectEval(_) | Self::IndirectEval(_) | Self::Internal => None,
        }
    }
}

/// A suspended activation: its frame record (`FrameRecord`), which owns the frame state,
/// and what its resumer reads. Suspending moves the frame's state into the record and
/// resuming moves it back out (`FrameRecord::into_frame`), so neither copies it nor gives up its storage.
#[derive(Clone)]
pub struct Continuation {
    pub frame: Box<FrameRecord>,
    pub completion: Resumption,
    pub resume_register: Option<crate::bytecode::Register>,
    pub promise: Value,
}

impl std::fmt::Debug for Continuation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Continuation")
            .field("frame", &self.frame)
            .field("completion", &self.completion)
            .field("resume_register", &self.resume_register)
            .finish_non_exhaustive()
    }
}

#[quench_macros::test_visible]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AsyncGeneratorOperation {
    Next,
    Return,
    Throw,
}

#[quench_macros::test_visible]
#[derive(Clone, Copy, Debug)]
pub(crate) struct AsyncGeneratorRequest {
    pub(crate) operation: AsyncGeneratorOperation,
    pub(crate) promise: Value,
    pub(crate) value: Value,
}

impl Continuation {
    /// `frame`, suspended with `completion`; `resume_register` receives the value it resumes
    /// with, and `promise` is an async activation's result.
    #[quench_macros::test_visible]
    pub(super) fn suspend(
        frame: Box<super::Frame>,
        completion: Resumption,
        resume_register: Option<crate::bytecode::Register>,
        promise: Value,
    ) -> Self {
        Self {
            frame: FrameRecord::capture(frame),
            completion,
            resume_register,
            promise,
        }
    }

    /// A lane resumes the frame as an activation over its register file, which stays in this
    /// continuation's record: the frame's address, which its box keeps until the run ends,
    /// and the register that takes the value the run resumes with. Every register is live
    /// while it runs: the caller settles them (`FrameRecord::settle_registers`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn begin_window(&mut self) -> (*mut FrameRecord, Option<Register>) {
        (&raw mut *self.frame, self.resume_register)
    }

    /// The program the suspended activation runs.
    pub(crate) fn program(&self) -> ProgramId {
        self.frame.program
    }

    /// Its edges, appended to `out`: the GC traces every suspended frame this way
    /// (`FrameRecord::extend_roots`).
    pub(crate) fn extend_roots(&self, out: &mut Vec<Value>) {
        self.frame.extend_roots(out);
        out.extend(match self.completion {
            Resumption::GeneratorStart => None,
            Resumption::Return(value) | Resumption::Yield(value) | Resumption::Await(value) => {
                Some(value)
            }
        });
        out.push(self.promise);
    }
}

use crate::snapshot::Snap;

/// A suspended activation as a snapshot records it: its frame record, then its resumer's.
impl Snap for Continuation {
    #[cold]
    fn snap(&self, writer: &mut crate::snapshot::Writer) -> crate::snapshot::SnapshotResult<()> {
        self.frame.snap(writer)?;
        self.completion.snap(writer)?;
        self.resume_register.snap(writer)?;
        self.promise.snap(writer)
    }

    #[cold]
    fn unsnap(reader: &mut crate::snapshot::Reader<'_>) -> crate::snapshot::SnapshotResult<Self> {
        Ok(Self {
            frame: Box::new(Snap::unsnap(reader)?),
            completion: Snap::unsnap(reader)?,
            resume_register: Snap::unsnap(reader)?,
            promise: Snap::unsnap(reader)?,
        })
    }
}

#[cfg(test)]
mod tests;
