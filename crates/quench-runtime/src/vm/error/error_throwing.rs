//! error objects: error throwing.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn error_is_error(&self, value: Value) -> bool {
        self.core
            .heap
            .object_record(value)
            .is_some_and(Object::has_error_data)
    }

    pub(in crate::vm) fn error_to_string(
        &mut self,
        program: &ResidualProgram,
        receiver: Value,
    ) -> Result<Value, JsError> {
        if receiver.is_null() || receiver.is_undefined() {
            return Err(self.type_error(
                program,
                "Error.prototype.toString called on nullish value".into(),
            ));
        }
        if !self.is_object_like(receiver) {
            return Err(self.type_error(
                program,
                "Error.prototype.toString called on non-object value".into(),
            ));
        }
        let (name, message) = self.error_name_and_message(program, receiver)?;
        let text = if name.len() == 0 {
            message
        } else if message.len() == 0 {
            name
        } else {
            let mut text = super::super::wtf16::JsStringBuilder::default();
            text.append(&name);
            text.append(&JsString::from_str(": "));
            text.append(&message);
            self.string_build_result(program, text.finish())?
        };
        Ok(self.core.heap.alloc_string(text))
    }

    /// The `name` and `message` of an error-like object, as strings: `Error` and the empty string
    /// for a property that is undefined.
    fn error_name_and_message(
        &mut self,
        program: &ResidualProgram,
        receiver: Value,
    ) -> Result<(JsString, JsString), JsError> {
        let name_atom = self.intern_atom("name");
        let message_atom = self.intern_atom("message");
        let name = self.get_property(program, receiver, name_atom)?;
        let name = if name.is_undefined() {
            JsString::from_str("Error")
        } else {
            self.coerce_js_string(program, name)?
        };
        let message = self.get_property(program, receiver, message_atom)?;
        let message = if message.is_undefined() {
            JsString::from_str("")
        } else {
            self.coerce_js_string(program, message)?
        };
        Ok((name, message))
    }

    #[quench_macros::test_visible]
    pub(crate) fn format_error(&mut self, program: &ResidualProgram, error: &JsError) -> String {
        let Some(value) = error.thrown_value() else {
            return error.to_string();
        };
        let Ok(display) = self.to_string(program, value) else {
            return error.to_string();
        };
        if display != "[object Object]" {
            return display;
        }
        let name_atom = self.intern_atom("name");
        let message_atom = self.intern_atom("message");
        let name = self
            .get_property(program, value, name_atom)
            .ok()
            .and_then(|value| self.core.heap.string(value).map(|name| name.to_string()))
            .unwrap_or_default();
        let message = self
            .get_property(program, value, message_atom)
            .ok()
            .and_then(|value| {
                self.core
                    .heap
                    .string(value)
                    .map(|message| message.to_string())
            })
            .unwrap_or_default();
        match (name.is_empty(), message.is_empty()) {
            (true, true) => display,
            (true, false) => message,
            (false, true) => name,
            (false, false) => format!("{name}: {message}"),
        }
    }

    pub fn type_error(&mut self, program: &ResidualProgram, text: String) -> JsError {
        let message = self.core.heap.alloc_string(JsString::from_str(&text));
        let object = self
            .construct_error_native(program, Native::TypeError, &[message])
            .unwrap_or(Value::UNDEFINED);
        JsError::thrown(object, text)
    }

    /// The ReferenceError for reading `atom` in its temporal dead zone, naming the binding as
    /// the source spells it.
    pub(in crate::vm) fn uninitialized_binding_error(
        &mut self,
        program: &ResidualProgram,
        atom: Atom,
    ) -> JsError {
        let name = crate::bytecode::source_binding_name(self.atom_name(atom)).to_owned();
        self.reference_error(
            program,
            format!("Cannot access '{name}' before initialization"),
        )
    }

    /// A host's module-load failure as its error object, with the host's `code` as an
    /// ordinary data property.
    pub(in crate::vm) fn module_load_error(
        &mut self,
        program: &ResidualProgram,
        error: crate::ModuleLoadError,
    ) -> JsError {
        let native = match error.kind {
            crate::ModuleLoadErrorKind::Error => Native::Error,
            crate::ModuleLoadErrorKind::TypeError => Native::TypeError,
        };
        let message = self
            .core
            .heap
            .alloc_string(JsString::from_str(&error.message));
        let object = match self.construct_error_native(program, native, &[message]) {
            Ok(object) => object,
            Err(failure) => return failure,
        };
        let code = error.code.map(|code| ("code", code.to_owned()));
        for (name, value) in code.into_iter().chain(error.fields) {
            let name = self.core.heap.alloc_string(JsString::from_str(name));
            let value = self.core.heap.alloc_string(JsString::from_str(&value));
            let defined = self.to_property_key(program, name).and_then(|key| {
                let record =
                    super::super::object_descriptors::PropertyDescriptorRecord::data(value);
                self.define_own_property_record(program, object, key, record)
            });
            if let Err(failure) = defined {
                return failure;
            }
        }
        JsError::thrown(object, error.message)
    }

    pub(in crate::vm) fn reference_error(
        &mut self,
        program: &ResidualProgram,
        text: String,
    ) -> JsError {
        let message = self.core.heap.alloc_string(JsString::from_str(&text));
        let object = self
            .construct_error_native(program, Native::ReferenceError, &[message])
            .unwrap_or(Value::UNDEFINED);
        JsError::thrown(object, format!("ReferenceError: {text}"))
    }

    pub(in crate::vm) fn enter_stack(&mut self) -> Result<crate::stack::StackGuard, JsError> {
        crate::stack::StackGuard::enter()
            .map_err(|crate::stack::StackExhausted| self.stack_exhaustion_error())
    }

    /// The error a call into a guest of `kind` raises when the guest call budget is spent:
    /// a Wasm callee traps, a JavaScript one throws `stack_exhaustion_error`.
    pub(in crate::vm) fn guest_exhaustion_error(
        &mut self,
        kind: crate::bytecode::ProgramKind,
    ) -> JsError {
        if kind == crate::bytecode::ProgramKind::Wasm {
            JsError::wasm_trap_error(crate::WasmTrap::CallStackExhausted)
        } else {
            self.stack_exhaustion_error()
        }
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn stack_exhaustion_error(&mut self) -> JsError {
        // Exhaustion must not invoke guest accessors or constructors.
        let prototype = self.core.realm.intrinsics.builtin_prototypes
            [&(self.core.realm.globals, Native::RangeError)];
        let object = self.core.heap.alloc_object(Object::error(prototype));
        let message = self
            .heap
            .alloc_string(crate::stack::STACK_EXHAUSTED_MESSAGE.into());
        self.set_builtin_value_named(object, "message", message)
            .expect("fresh error object accepts message");
        // A stack-limit error is created without invoking guest constructors,
        // but it should still preserve the active guest call sites for APIs
        // such as Worker error events that serialize the thrown Error. The
        // capture runs on the exhausted stack: an exhaustion it raises itself
        // keeps no call sites, so the outer capture fails instead of recursing.
        thread_local! {
            static CAPTURING_EXHAUSTION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        if !CAPTURING_EXHAUSTION.with(std::cell::Cell::get)
            && let Some(program) = self
                .frames
                .last()
                .and_then(|frame| self.program_state.programs.get(frame.program))
        {
            CAPTURING_EXHAUSTION.with(|capturing| capturing.set(true));
            let _ = self.error_capture_stack_trace(&program, &[object]);
            CAPTURING_EXHAUSTION.with(|capturing| capturing.set(false));
        }
        JsError::thrown(object, crate::stack::STACK_EXHAUSTED_MESSAGE.into())
    }

    pub fn range_error(&mut self, program: &ResidualProgram, text: String) -> JsError {
        let message = self.core.heap.alloc_string(JsString::from_str(&text));
        let object = self
            .construct_error_native(program, Native::RangeError, &[message])
            .unwrap_or(Value::UNDEFINED);
        JsError::thrown(object, text)
    }

    pub(in crate::vm) fn uri_error(&mut self, program: &ResidualProgram, text: String) -> JsError {
        let message = self.core.heap.alloc_string(JsString::from_str(&text));
        let object = self
            .construct_error_native(program, Native::URIError, &[message])
            .unwrap_or(Value::UNDEFINED);
        JsError::thrown(object, text)
    }

    pub fn thrown_value_for(&mut self, program: &ResidualProgram, error: JsError) -> Value {
        if let Some(value) = error.thrown_value() {
            return value;
        }
        if let Some(native) = wasm_error_native(&error) {
            return self
                .wasm_js_error(program, native, error.into_message())
                .thrown_value()
                .unwrap_or(Value::UNDEFINED);
        }
        let text = error.into_message();
        let native = native_for_error_text(&text);
        let message = self.core.heap.alloc_string(JsString::from_str(&text));
        self.construct_error_native(program, native, &[message])
            .unwrap_or(Value::UNDEFINED)
    }
}

/// The `WebAssembly` namespace's error an error that is a Wasm trap or link failure surfaces as.
fn wasm_error_native(error: &JsError) -> Option<Native> {
    // Traps and link failures surface as the `WebAssembly` namespace's errors.
    if error.wasm_trap().is_some() {
        Some(Native::WasmRuntimeError)
    } else if error.wasm_link_error().is_some() {
        Some(Native::WasmLinkError)
    } else {
        None
    }
}

/// The text fragments that name each error kind in a thrown message, lowercased.
const TYPE_ERROR_MARKERS: &[&str] = &[
    "typeerror",
    "cannot ",
    "not callable",
    "not a constructor",
    "not an object",
    "must be ",
    "requires ",
    "not iterable",
];
const REFERENCE_ERROR_MARKERS: &[&str] =
    &["referenceerror", "not defined", "before initialization"];
const RANGE_ERROR_MARKERS: &[&str] = &["rangeerror", "out of range", "invalid array length"];

/// The error constructor a thrown message names: the kind its text spells, or `Error` when none
/// does.
fn native_for_error_text(text: &str) -> Native {
    let normalized = text.to_ascii_lowercase();
    let mentions = |markers: &[&str]| markers.iter().any(|marker| normalized.contains(marker));
    if mentions(TYPE_ERROR_MARKERS) {
        Native::TypeError
    } else if mentions(REFERENCE_ERROR_MARKERS) {
        Native::ReferenceError
    } else if mentions(RANGE_ERROR_MARKERS) {
        Native::RangeError
    } else if normalized.contains("syntaxerror") {
        Native::SyntaxError
    } else {
        Native::Error
    }
}
