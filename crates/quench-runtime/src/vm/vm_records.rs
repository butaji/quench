//! Records the VM returns and keys by: call targets, step outcomes, method guards and property attributes.


use super::*;
use quench_edge::ShapeId;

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
    /// A frame the step pushed, which the loop runs; `callee` is the handle its push minted.
    PushFrame {
        destination: Register,
        callee: dispatch_frame::FrameHandle<dispatch_frame::Live>,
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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

#[quench_macros::test_visible]
pub(in crate::vm) const EMPTY_METHOD_FACT: MethodFact = MethodFact {
    owner: Value::NULL,
    depth: 0,
    resting: None,
};

#[quench_macros::test_visible]
pub(in crate::vm) const EMPTY_METHOD_CACHE: MethodCache = MethodCache {
    shape: ShapeId::from_raw(u32::MAX),
    atom: Atom::from_raw(u32::MAX),
    proto: Value::UNDEFINED,
    callee: Value::NULL,
    fact: EMPTY_METHOD_FACT,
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
    /// A data property that can be neither written, enumerated nor reconfigured.
    pub const FROZEN: Self = Self::data(false, false, false);
    /// A data property that cannot be written or enumerated but can be reconfigured: a built-in
    /// constant such as a function's `length` or `name`, or `Symbol.toStringTag`.
    pub const READ_ONLY: Self = Self::data(false, false, true);
    /// The data property ECMA-262 gives a built-in's function and value properties (clause 18):
    /// writable and configurable, not enumerable.
    pub const BUILTIN: Self = Self::data(true, false, true);

    /// A data property with the given flags.
    pub const fn data(writable: bool, enumerable: bool, configurable: bool) -> Self {
        Self {
            writable,
            enumerable,
            configurable,
            accessor: false,
            getter: None,
            setter: None,
        }
    }

    /// The accessor property ECMA-262 gives a built-in (clause 18): `getter` and `setter`,
    /// configurable, not enumerable.
    pub const fn builtin_accessor(getter: Option<Value>, setter: Option<Value>) -> Self {
        Self {
            writable: false,
            enumerable: false,
            configurable: true,
            accessor: true,
            getter,
            setter,
        }
    }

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
pub(in crate::vm) const DEFAULT_PROPERTY_ATTRIBUTES: PropertyAttributes = PropertyAttributes::data(true, true, true);
