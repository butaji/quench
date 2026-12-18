use super::property_key::PropertyKey;
use super::*;
pub(crate) mod stack_capture;
pub use stack_capture::FrameSite;

const FUNCTION_PROTOTYPE_LENGTH: f64 = 0.0;
const ERROR_OPTIONS_ARGUMENT: usize = 1;
const SUPPRESSED_MESSAGE_ARGUMENT: usize = 2;
const DEFAULT_STACK_TRACE_LIMIT: usize = 10;

const CALL_SITE_METHODS: &[(Atom, Native)] = &[
    (crate::vm::static_atoms::static_atom!("getColumnNumber"), Native::CallSiteGetColumnNumber),
    (crate::vm::static_atoms::static_atom!("getEvalOrigin"), Native::CallSiteGetEvalOrigin),
    (crate::vm::static_atoms::static_atom!("getFileName"), Native::CallSiteGetFileName),
    (crate::vm::static_atoms::static_atom!("getFunction"), Native::CallSiteGetFunction),
    (crate::vm::static_atoms::static_atom!("getFunctionName"), Native::CallSiteGetFunctionName),
    (crate::vm::static_atoms::static_atom!("getLineNumber"), Native::CallSiteGetLineNumber),
    (crate::vm::static_atoms::static_atom!("getMethodName"), Native::CallSiteGetMethodName),
    (crate::vm::static_atoms::static_atom!("getThis"), Native::CallSiteGetThis),
    (crate::vm::static_atoms::static_atom!("getTypeName"), Native::CallSiteGetTypeName),
    (crate::vm::static_atoms::static_atom!("isConstructor"), Native::CallSiteIsConstructor),
    (crate::vm::static_atoms::static_atom!("isEval"), Native::CallSiteIsEval),
    (crate::vm::static_atoms::static_atom!("isNative"), Native::CallSiteIsNative),
    (crate::vm::static_atoms::static_atom!("toString"), Native::CallSiteToString),
];

pub(super) const ERROR_CONSTRUCTORS: &[(Atom, Native)] = &[
    (crate::vm::static_atoms::static_atom!("Error"), Native::Error),
    (crate::vm::static_atoms::static_atom!("AggregateError"), Native::AggregateError),
    (crate::vm::static_atoms::static_atom!("SuppressedError"), Native::SuppressedError),
    (crate::vm::static_atoms::static_atom!("EvalError"), Native::EvalError),
    (crate::vm::static_atoms::static_atom!("RangeError"), Native::RangeError),
    (crate::vm::static_atoms::static_atom!("ReferenceError"), Native::ReferenceError),
    (crate::vm::static_atoms::static_atom!("SyntaxError"), Native::SyntaxError),
    (crate::vm::static_atoms::static_atom!("TypeError"), Native::TypeError),
    (crate::vm::static_atoms::static_atom!("URIError"), Native::URIError),
];

/// The `length` of `Error.captureStackTrace`: the target object and its constructor filter.
const CAPTURE_STACK_TRACE_LENGTH: u8 = 2;

pub(super) const fn error_native_length(native: Native) -> Option<u8> {
    Some(match native {
        Native::ErrorIsError => 1,
        Native::ErrorCaptureStackTrace => CAPTURE_STACK_TRACE_LENGTH,
        Native::ErrorStackSetter => 1,
        Native::ErrorToString
        | Native::CallSiteConstructor
        | Native::ErrorStackGetter
        | Native::CallSiteGetFileName
        | Native::CallSiteGetThis
        | Native::CallSiteGetFunction
        | Native::CallSiteGetFunctionName
        | Native::CallSiteGetLineNumber
        | Native::CallSiteGetColumnNumber
        | Native::CallSiteGetTypeName
        | Native::CallSiteGetMethodName
        | Native::CallSiteIsEval
        | Native::CallSiteGetEvalOrigin
        | Native::CallSiteIsConstructor
        | Native::CallSiteIsNative
        | Native::CallSiteToString => 0,
        _ => return None,
    })
}
use crate::Value;
mod thrown_primitive;
use crate::host::{CapabilityId, HostContext};
use std::fmt;
pub(super) use thrown_primitive::primitive_detail;

mod call_sites;
mod error_constructors;
mod error_throwing;
mod host_calls;
mod realm_bindings;
mod realm_global;
mod stack_property;

#[derive(Debug)]
pub struct JsError(pub ErrorMessage);

#[derive(Debug)]
pub struct ErrorMessage {
    payload: Box<ErrorPayload>,
}

#[derive(Debug)]
struct ErrorPayload {
    description: ErrorDescription,
    thrown: Option<Value>,
    source_location: Option<ErrorSourceLocation>,
    /// Set only on the error a script compile returns: why the compile rejected the source.
    compile_failure: Option<CompileFailureKind>,
}

/// Why a script compile failed, as the host's compile diagnostics classify it. The thrown
/// SyntaxError is the same for both; only the embedder can tell them apart from this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompileFailureKind {
    /// Parsing or ECMAScript early-error validation rejected the source (`Diagnostic::is_syntax_error`).
    Syntax,
    /// A backend limit or unsupported syntax rejected the source: the source may be valid.
    Unsupported,
}

#[derive(Debug)]
struct ErrorSourceLocation {
    file: String,
    line: u32,
    column: u32,
    source_line: Option<String>,
}

#[derive(Debug)]
enum ErrorDescription {
    Text {
        message: String,
    },
    /// A thrown primitive, whose message is made only when read (`thrown_primitive`).
    ThrownPrimitive,
    ExecutionTerminated,
    CoroutineYield,
    DataClone(String),
    WasmTrap(crate::WasmTrap),
    WasmException,
    WasmLink(String),
}

impl From<&str> for ErrorMessage {
    fn from(value: &str) -> Self {
        Self::from(value.to_owned())
    }
}

impl From<String> for ErrorMessage {
    fn from(message: String) -> Self {
        Self {
            payload: Box::new(ErrorPayload {
                description: ErrorDescription::Text { message },
                thrown: None,
                source_location: None,
                compile_failure: None,
            }),
        }
    }
}

impl fmt::Display for JsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0.payload.description {
            ErrorDescription::Text { message, .. } | ErrorDescription::WasmLink(message) => {
                f.write_str(message)
            }
            ErrorDescription::ThrownPrimitive => f.write_str(&self.primitive_message()),
            ErrorDescription::DataClone(message) => write!(f, "DataCloneError: {message}"),
            ErrorDescription::WasmTrap(trap) => fmt::Display::fmt(trap, f),
            ErrorDescription::WasmException => f.write_str("uncaught Wasm exception"),
            ErrorDescription::ExecutionTerminated => f.write_str("execution terminated"),
            ErrorDescription::CoroutineYield => f.write_str("coroutine yield"),
        }
    }
}

impl JsError {
    fn described(description: ErrorDescription, thrown: Option<Value>) -> Self {
        Self(ErrorMessage {
            payload: Box::new(ErrorPayload {
                description,
                thrown,
                source_location: None,
                compile_failure: None,
            }),
        })
    }

    /// Mark this error as a script compile's failure of `kind`. The message and the thrown
    /// value are unchanged.
    pub(crate) fn with_compile_failure(mut self, kind: CompileFailureKind) -> Self {
        self.0.payload.compile_failure = Some(kind);
        self
    }

    /// Why the script compile that returned this error failed; `None` for any error that is
    /// not a compile's diagnostic (a host failure, a stack exhaustion, a thrown guest error).
    pub fn compile_failure(&self) -> Option<CompileFailureKind> {
        self.0.payload.compile_failure
    }

    pub fn execution_terminated() -> Self {
        Self::described(ErrorDescription::ExecutionTerminated, None)
    }
    /// A host termination is uncatchable, not a guest Error object or throw.
    /// A JavaScript exception: thrown by guest code or raised as a JavaScript error, as
    /// opposed to a Wasm exception, a trap, a link failure or a terminated execution.
    pub fn is_javascript_exception(&self) -> bool {
        matches!(
            self.0.payload.description,
            ErrorDescription::Text { .. }
                | ErrorDescription::ThrownPrimitive
                | ErrorDescription::DataClone(_)
        )
    }

    pub fn is_execution_terminated(&self) -> bool {
        matches!(
            self.0.payload.description,
            ErrorDescription::ExecutionTerminated
        )
    }

    pub(in crate::vm) fn coroutine_yield() -> Self {
        Self::described(ErrorDescription::CoroutineYield, None)
    }

    pub(in crate::vm) fn is_coroutine_yield(&self) -> bool {
        matches!(
            self.0.payload.description,
            ErrorDescription::CoroutineYield
        )
    }

    pub fn thrown(value: Value, message: String) -> Self {
        Self::described(ErrorDescription::Text { message }, Some(value))
    }

    pub(crate) fn data_clone(value: Value, message: &str) -> Self {
        let mut error = Self::thrown(value, String::new());
        error.0.payload.description = ErrorDescription::DataClone(message.to_owned());
        error
    }

    /// A serialization failure generated by the clone algorithm, not a getter's throw.
    pub fn data_clone_failure_message(&self) -> Option<&str> {
        match &self.0.payload.description {
            ErrorDescription::DataClone(message) => Some(message),
            _ => None,
        }
    }

    /// The first escaping throw site, owned by compiler source metadata.
    pub fn source_location(&self) -> Option<(&str, u32, u32, Option<&str>)> {
        self.0.payload.source_location.as_ref().map(|location| {
            (
                location.file.as_str(),
                location.line,
                location.column,
                location.source_line.as_deref(),
            )
        })
    }

    pub fn capture_source_location(&mut self, program: &ResidualProgram, function: u32, pc: u32) {
        if self.0.payload.source_location.is_some() {
            return;
        }
        let Some(position) = program.source_position(function, pc) else {
            return;
        };
        let source_line = program
            .source
            .as_ref()
            .and_then(|source| source.source_line(position.line))
            .map(str::to_owned);
        self.0.payload.source_location = Some(ErrorSourceLocation {
            file: program.source_name.clone(),
            line: position.line,
            column: position.column,
            source_line,
        });
    }

    pub fn thrown_value(&self) -> Option<Value> {
        self.0.payload.thrown
    }

    pub(crate) fn replace_thrown_value(&mut self, value: Value) {
        self.0.payload.thrown = Some(value);
    }

    /// Inspect a thrown Wasm exception independently of guest traps and JS throws.
    pub fn wasm_exception(&self) -> Option<Value> {
        matches!(self.0.payload.description, ErrorDescription::WasmException)
            .then_some(self.0.payload.thrown)
            .flatten()
    }

    pub(crate) fn thrown_wasm_exception(value: Value) -> Self {
        Self::described(ErrorDescription::WasmException, Some(value))
    }

    /// Inspect a typed WebAssembly trap without treating it as a JS throw.
    pub fn wasm_trap(&self) -> Option<crate::WasmTrap> {
        match self.0.payload.description {
            ErrorDescription::WasmTrap(trap) => Some(trap),
            _ => None,
        }
    }

    pub fn wasm_trap_error(trap: crate::WasmTrap) -> Self {
        Self::described(ErrorDescription::WasmTrap(trap), None)
    }

    /// Link failures are neither guest traps nor unsupported residual operations.
    pub fn wasm_link_error(&self) -> Option<&str> {
        match &self.0.payload.description {
            ErrorDescription::WasmLink(message) => Some(message),
            _ => None,
        }
    }

    pub(crate) fn wasm_link(message: impl Into<String>) -> Self {
        Self::described(ErrorDescription::WasmLink(message.into()), None)
    }

    pub fn validation(message: String) -> Self {
        Self(ErrorMessage::from(format!(
            "invalid residual program: {message}"
        )))
    }

    /// Whether this is a JavaScript error whose message is `text`.
    pub fn has_message(&self, text: &str) -> bool {
        matches!(&self.0.payload.description, ErrorDescription::Text { message, .. } if message == text)
            || matches!(
                self.0.payload.description,
                ErrorDescription::ThrownPrimitive
            ) && self.primitive_message_is(text)
    }

    pub(super) fn into_message(self) -> String {
        if matches!(
            self.0.payload.description,
            ErrorDescription::ThrownPrimitive
        ) {
            return self.primitive_message();
        }
        match self.0.payload.description {
            ErrorDescription::ThrownPrimitive => unreachable!("answered above"),
            ErrorDescription::Text { message, .. } | ErrorDescription::WasmLink(message) => message,
            ErrorDescription::DataClone(message) => format!("DataCloneError: {message}"),
            ErrorDescription::WasmTrap(trap) => trap.to_string(),
            ErrorDescription::WasmException => "uncaught Wasm exception".into(),
            ErrorDescription::ExecutionTerminated => "execution terminated".into(),
            ErrorDescription::CoroutineYield => "coroutine yield".into(),
        }
    }
}

impl Vm {
    pub(super) fn install_errors(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        for &(name, native) in ERROR_CONSTRUCTORS {
            let native_function = self.native_value(native);
            self.global(program, name, native_function)?;
        }
        Ok(())
    }
}
