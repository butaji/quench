//! Records the VM returns and keys by: call targets, step outcomes, method guards and property attributes.

use super::*;

#[quench_macros::test_visible]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::vm) enum CallTarget {
    User(ProgramId, u32, Value),
    Native(Native),
}

pub enum StepResult {
    Continue,
    TailCall,
    #[cfg_attr(not(feature = "native-execution"), allow(dead_code))]
    ResumeFrames(Box<dispatch_frame::RecoveredCalls>),
    PushFrame {
        destination: Register,
        call_guard: crate::stack::GuestCallGuard,
        completion: CallCompletion,
    },
    Return(Value),
    /// A suspension point (`await`, `yield`) that leaves the general loop.
    Suspend(Suspended),
}

/// The facts of one suspension point, shared by `StepResult::Suspend` and
/// `FrameOutcome::Suspend`: the value handed out and the register that receives the resumption.
pub enum Suspended {
    Await {
        value: Value,
        destination: Register,
    },
    Yield {
        value: Value,
        destination: Register,
        delegated_result: Option<Value>,
    },
}

pub enum FrameOutcome {
    Complete(Value),
    ConstructComplete {
        value: Value,
        this: Value,
    },
    ParameterInitializationComplete,
    /// A suspension, with the activation's frame when the caller retains it. The frame is boxed
    /// so every `FrameOutcome` stays a few words: the common completions move it through each
    /// call return.
    Suspend(Suspended, Option<Box<Frame>>),
}

impl FrameOutcome {
    /// The value a call's completed activation yields: a return, or a constructor's.
    #[inline(always)]
    pub fn into_value(self) -> Result<Value, JsError> {
        match self {
            Self::Complete(value) | Self::ConstructComplete { value, .. } => Ok(value),
            Self::ParameterInitializationComplete => Err(JsError(
                "parameter initialization escaped a generator activation".into(),
            )),
            Self::Suspend(Suspended::Await { .. }, _) => {
                Err(JsError("await requires async continuation".into()))
            }
            Self::Suspend(Suspended::Yield { .. }, _) => {
                Err(JsError("yield requires generator continuation".into()))
            }
        }
    }
}

#[cfg(feature = "profile-aggregate")]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::vm) struct MethodCacheKey {
    pub(in crate::vm) site: usize,
    pub(in crate::vm) shape: u32,
    pub(in crate::vm) proto: Value,
}

#[cfg(feature = "profile-aggregate")]
#[derive(Clone, Copy)]
pub(in crate::vm) struct InvalidatedMethod {
    pub(in crate::vm) target: CallTarget,
    pub(in crate::vm) reason: u8,
}

#[quench_macros::test_visible]
pub(in crate::vm) const EMPTY_METHOD_GUARD: MethodGuard = MethodGuard {
    owner: Value::NULL,
    owner_shape: u32::MAX,
    slot: 0,
    depth: 0,
};

#[quench_macros::test_visible]
pub(in crate::vm) const EMPTY_METHOD_CACHE: MethodCache = MethodCache {
    shape: u32::MAX,
    atom: u32::MAX,
    proto: Value::UNDEFINED,
    callee: Value::NULL,
    guard: EMPTY_METHOD_GUARD,
    target: None,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PropertyAttributes {
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
    pub accessor: bool,
    pub getter: Option<Value>,
    pub setter: Option<Value>,
}

impl PropertyAttributes {
    /// CanDeclareGlobalFunction accepts a configurable property, or an
    /// enumerable, writable data property when it cannot be reconfigured.
    pub(in crate::vm) fn permits_global_function_declaration(self) -> bool {
        self.configurable || (!self.accessor && self.writable && self.enumerable)
    }
}

pub(in crate::vm) const DEFAULT_SHAPE_ATTRIBUTES: ShapeAttributes = ShapeAttributes {
    writable: true,
    enumerable: true,
    configurable: true,
    accessor: false,
    accessors: NO_SHAPE_ACCESSORS,
};

#[quench_macros::test_visible]
pub(in crate::vm) const DEFAULT_PROPERTY_ATTRIBUTES: PropertyAttributes = PropertyAttributes {
    writable: true,
    enumerable: true,
    configurable: true,
    accessor: false,
    getter: None,
    setter: None,
};
