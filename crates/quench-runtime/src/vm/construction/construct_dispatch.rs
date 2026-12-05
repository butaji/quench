//! Function construction: construct dispatch.

use super::*;

/// Whether `args` starts with a value `Object` boxes rather than returning: one that is not nullish.
fn object_constructor_has_value(args: &[Value]) -> bool {
    args.first()
        .is_some_and(|value| !value.is_null() && !value.is_undefined())
}

/// The core language natives that are constructors.
fn core_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::Function
            | Native::CallSiteConstructor
            | Native::AbstractModuleSource
            | Native::AsyncFunction
            | Native::GeneratorFunction
            | Native::AsyncGeneratorFunction
            | Native::Iterator
            | Native::Object
            | Native::Proxy
            | Native::Array
    )
}

/// The array buffer and typed array natives that are constructors.
fn buffer_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::TypedArray
            | Native::ArrayBuffer
            | Native::SharedArrayBuffer
            | Native::Uint8Array
            | Native::Uint8ClampedArray
            | Native::Uint16Array
            | Native::Uint32Array
            | Native::Int8Array
            | Native::Int16Array
            | Native::Int32Array
            | Native::BigInt64Array
            | Native::BigUint64Array
            | Native::Float16Array
            | Native::Float32Array
            | Native::Float64Array
            | Native::DataView
    )
}

/// The keyed collection, weak and disposable natives that are constructors.
fn collection_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::Map
            | Native::Set
            | Native::ShadowRealm
            | Native::WeakMap
            | Native::WeakSet
            | Native::WeakRef
            | Native::FinalizationRegistry
            | Native::DisposableStack
            | Native::AsyncDisposableStack
    )
}

/// The error, primitive wrapper, date and pattern natives that are constructors.
fn value_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::Date
            | Native::BigInt
            | Native::Error
            | Native::AggregateError
            | Native::SuppressedError
            | Native::EvalError
            | Native::RangeError
            | Native::ReferenceError
            | Native::SyntaxError
            | Native::TypeError
            | Native::RealmTypeError
            | Native::URIError
            | Native::RegExp
            | Native::String
            | Native::Boolean
            | Native::Number
    )
}

/// The Intl natives that are constructors.
fn intl_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::IntlNumberFormat
            | Native::IntlCollator
            | Native::IntlPluralRules
            | Native::IntlDateTimeFormat
            | Native::IntlDisplayNames
            | Native::IntlDurationFormat
            | Native::IntlListFormat
            | Native::IntlLocale
            | Native::IntlRelativeTimeFormat
            | Native::IntlSegmenter
    )
}

/// The promise, symbol and Temporal natives that are constructors.
fn promise_temporal_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::Promise
            | Native::Symbol
            | Native::TemporalDuration
            | Native::TemporalPlainTime
            | Native::TemporalInstant
            | Native::TemporalPlainDate
            | Native::TemporalPlainDateTime
            | Native::TemporalZonedDateTime
            | Native::TemporalPlainMonthDay
            | Native::TemporalPlainYearMonth
    )
}

/// The WebAssembly natives that are constructors.
fn wasm_constructor_native(native: Native) -> bool {
    matches!(
        native,
        Native::WasmModule
            | Native::WasmInstance
            | Native::WasmMemory
            | Native::WasmTable
            | Native::WasmGlobal
            | Native::WasmTag
            | Native::WasmCompileError
            | Native::WasmLinkError
            | Native::WasmRuntimeError
    )
}

/// Whether a native function is a constructor, by the domain it belongs to.
fn native_is_constructor(native: Native) -> bool {
    core_constructor_native(native)
        || buffer_constructor_native(native)
        || collection_constructor_native(native)
        || value_constructor_native(native)
        || intl_constructor_native(native)
        || promise_temporal_constructor_native(native)
        || wasm_constructor_native(native)
}

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn is_constructable(&self, value: Value) -> bool {
        let Some(FunctionRecord { kind, env, .. }) = self.heap.function(value) else {
            return matches!(
                self.heap.get(value),
                Some(Cell::Proxy {
                    kind: ProxyKind::Constructor,
                    ..
                })
            );
        };
        match kind {
            FunctionKind::Native(Native::HostFunction) => self.host_function_constructible(*env),
            FunctionKind::User(program_id, id) => {
                self.programs.get(*program_id).is_some_and(|program| {
                    program.functions.get(*id as usize).is_some_and(|function| {
                        let header = function.header();
                        header.constructible && !header.is_async && !header.is_generator
                    })
                })
            }
            FunctionKind::Native(Native::FunctionBoundCall) => self
                .own_property(*env, self.runtime_atoms.bound_target)
                .is_some_and(|target| self.is_constructable(target)),
            FunctionKind::Native(native) => native_is_constructor(*native),
        }
    }

    pub fn construct_value(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.construct_value_with_new_target(p, callee, callee, args)
    }

    /// Whether `callee` is a native whose construction may run beside a lane's frameless
    /// activations (`DeferredLaneCall`): any but a host function and a bound function. An
    /// error constructor's stack capture reads the activations from the lane's frame walk
    /// (`Vm::lane_stack_sites`, frame-switches.md §5), or makes them frames where the walk
    /// declines, as every other observation point does.
    pub fn constructs_beside_activations(&self, callee: Value) -> bool {
        matches!(
            self.heap.function(callee),
            Some(FunctionRecord { kind: FunctionKind::Native(native), .. })
                if !matches!(native, Native::HostFunction | Native::FunctionBoundCall)
        )
    }

    pub fn construct_value_with_new_target(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        new_target: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if let Some(constructed) = self.construction_shortcut(p, callee, new_target, args) {
            return constructed;
        }
        self.with_call_roots(
            std::iter::once(callee)
                .chain(std::iter::once(new_target))
                .chain(args.iter().copied()),
            |vm| vm.construct_with_rooted_operands(p, callee, new_target, args),
        )
    }

    /// [[Construct]] of `callee` with `new_target` and `args`, which the caller has rooted.
    fn construct_with_rooted_operands(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        new_target: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let _stack = self.enter_stack()?;
        if matches!(self.heap.get(callee), Some(Cell::Proxy { .. })) {
            return self.proxy_construct(p, callee, new_target, args);
        }
        self.ensure_constructors(p, callee, new_target)?;
        let (kind, derived_constructor) = self.constructed_function_kind(callee);
        match kind {
            FunctionKind::User(program_id, id) => {
                self.ensure_user_constructor(p, callee, program_id, id)?;
                self.construct_ordinary(p, callee, new_target, args, derived_constructor)
            }
            FunctionKind::Native(Native::FunctionBoundCall) => {
                self.construct_bound(p, callee, new_target, args)
            }
            FunctionKind::Native(Native::HostFunction) => {
                self.construct_ordinary(p, callee, new_target, args, derived_constructor)
            }
            FunctionKind::Native(native) => {
                self.construct_native_value(p, callee, native, new_target, args)
            }
        }
    }

    /// The TypeError of a construction whose `callee` or `new_target` is not a constructor.
    fn ensure_constructors(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        new_target: Value,
    ) -> Result<(), JsError> {
        if !self.is_constructable(callee) {
            return Err(self.type_error(
                p,
                super::super::call_printer::NOT_CONSTRUCTOR_MESSAGE.into(),
            ));
        }
        if !self.is_constructable(new_target) {
            return Err(self.type_error(p, "newTarget is not a constructor".into()));
        }
        Ok(())
    }

    /// The kind of `callee`'s function, and whether it is a derived class constructor.
    fn constructed_function_kind(&self, callee: Value) -> (FunctionKind, bool) {
        match self.heap.function(callee) {
            Some(FunctionRecord { kind, .. }) => {
                let derived = match kind {
                    FunctionKind::User(program_id, id) => {
                        self.programs.get(*program_id).is_some_and(|program| {
                            program
                                .function_get(*id as usize)
                                .is_some_and(|function| function.derived_constructor)
                        })
                    }
                    _ => false,
                };
                (*kind, derived)
            }
            _ => unreachable!("IsConstructor accepted a non-function target"),
        }
    }

    /// The TypeError of constructing user function `id` of `program_id` when it cannot be a
    /// constructor: no program or function there, not constructible, async, a generator, or an
    /// arrow function (one without its own `prototype`).
    fn ensure_user_constructor(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        program_id: ProgramId,
        id: u32,
    ) -> Result<(), JsError> {
        let Some(program) = self.programs.get(program_id) else {
            return Err(self.type_error(p, "function belongs to an unavailable program".into()));
        };
        let Some(function) = program.function_get(id as usize) else {
            return Err(self.type_error(p, "function index is outside its program".into()));
        };
        if !function.constructible {
            return Err(self.type_error(
                p,
                super::super::call_printer::NOT_CONSTRUCTOR_MESSAGE.into(),
            ));
        }
        if function.is_async {
            return Err(JsError("async function is not a constructor".into()));
        }
        if function.is_generator {
            return Err(JsError("generator function is not a constructor".into()));
        }
        if self
            .known_prototype_atom()
            .is_some_and(|atom| self.own_property(callee, atom).is_none())
        {
            return Err(JsError("arrow function is not a constructor".into()));
        }
        Ok(())
    }

    /// [[Construct]] of bound function `callee`: its target, with its bound arguments in front of
    /// `args`, and a `new.target` that is the target unless it is the bound function itself.
    fn construct_bound(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        new_target: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let env = match self.heap.function(callee) {
            Some(FunctionRecord { env, .. }) => *env,
            _ => return Err(self.type_error(p, "invalid bound function".into())),
        };
        let target_atom = self.runtime_atoms.bound_target;
        let args_atom = self.runtime_atoms.bound_args;
        let target = self
            .own_property(env, target_atom)
            .ok_or_else(|| self.type_error(p, "invalid bound function".into()))?;
        let bound_args = self
            .own_property(env, args_atom)
            .and_then(|value| {
                self.heap
                    .array_elements(value)
                    .map(|elements| elements.to_vec())
            })
            .unwrap_or_default();
        let mut arguments = bound_args;
        arguments.extend_from_slice(args);
        let new_target = if new_target == callee {
            target
        } else {
            new_target
        };
        self.construct_value_with_new_target(p, target, new_target, &arguments)
    }

    /// [[Construct]] of the native constructor `native` of `callee`, in `callee`'s realm, which
    /// then completes the object it made for `new_target` and records the constructed value.
    fn construct_native_value(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        native: Native,
        new_target: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let realm = self.function_realm(p, callee)?;
        let previous_global = self.switch_realm_global(realm);
        let result = self.construct_native_with_new_target(p, native, args, new_target);
        self.switch_realm_global(previous_global);
        let result = self.native_constructed_prototype(p, native, result?, new_target, args)?;
        // Object(value) can preserve an existing object or box a
        // primitive through that primitive's own creation path.
        let preserves_origin =
            native == Native::Object && callee == new_target && object_constructor_has_value(args);
        if native != Native::Proxy && !preserves_origin {
            self.capture_constructed_value(result, callee, callee == new_target);
        }
        Ok(result)
    }

    /// `result`, a native's new object, with the prototype `new_target` gives it, where the
    /// native does not pick its own prototype.
    fn native_constructed_prototype(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        result: Value,
        new_target: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let takes_new_target_prototype = self.intl_constructor_prototypes(native).is_none()
            && !native.constructs_from_new_target()
            && native != Native::Proxy
            && !(native == Native::Object
                && new_target == self.native_value(Native::Object)
                && object_constructor_has_value(args));
        if takes_new_target_prototype {
            self.set_constructed_prototype(p, result, new_target, native)
        } else {
            Ok(result)
        }
    }

    /// [[Construct]] of an ordinary function or a class constructor: its body runs with `this` the
    /// receiver made for `new_target`, or none for a derived constructor, whose `super()` makes it.
    fn construct_ordinary(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        new_target: Value,
        args: &[Value],
        derived_constructor: bool,
    ) -> Result<Value, JsError> {
        let object = if derived_constructor {
            Value::UNDEFINED
        } else {
            self.allocate_constructed_receiver(p, callee, new_target)?
        };
        let previous_target = self.construct_target;
        self.set_construct_target(Some(ConstructionTarget { callee, new_target }));
        let result = if derived_constructor {
            self.call_user_for_construct(p, callee, args)
                .map(|(value, this)| (value, Some(this)))
        } else {
            self.call_value(p, callee, object, args)
                .map(|value| (value, None))
        };
        self.set_construct_target(previous_target);
        let (result, this) = result?;
        if self.is_object_like(result) {
            return Ok(result);
        }
        if derived_constructor {
            return self.derived_construct_value(p, result, this.unwrap_or(Value::DELETED));
        }
        Ok(object)
    }

    /// The receiver a base constructor's body runs on: an object under `new_target`'s prototype,
    /// with its layout preshaped for `callee`.
    fn allocate_constructed_receiver(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        new_target: Value,
    ) -> Result<Value, JsError> {
        let proto = self.prototype_from_constructor(p, new_target)?;
        let mut object = Self::empty_object(proto);
        self.capture_constructed_name(&mut object, callee, callee == new_target);
        let start = object.shape();
        let object = self.heap.alloc_object(object);
        // `callee`'s body runs next on it: its constant layout and the storage
        // `new_target`'s receivers reach (`preshaped_receiver`).
        self.preshape_receiver(object, start, callee, new_target);
        Ok(object)
    }

    /// What [[Construct]] of a derived constructor whose body completed with `value` yields,
    /// its frame's `this` binding being `this` (`Value::DELETED` while uninitialized)
    /// (ECMA-262 10.2.2 steps 10-12): an object it returns, else its `this` binding for
    /// `undefined`, which `super(...)` must have initialized; any other value is a TypeError.
    /// The recursive construction (`construct_value_with_new_target`) and the pending call of
    /// one pushed in place (`CallCompletion::DerivedConstructor`) both complete through it.
    pub(in crate::vm) fn derived_construct_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        this: Value,
    ) -> Result<Value, JsError> {
        if self.is_object_like(value) {
            return Ok(value);
        }
        if !value.is_undefined() {
            return Err(self.type_error(
                p,
                "derived constructor may only return an object or undefined".into(),
            ));
        }
        if this.is_deleted() {
            return Err(self.reference_error(
                p,
                "Must call super constructor before returning from derived constructor".into(),
            ));
        }
        Ok(this)
    }

    /// Whether `derived_construct_value` of `value` and `this` completes without an error, so a
    /// lane may finish the construction itself (`lane_return_script_frame`).
    pub fn derived_construct_completes(&self, value: Value, this: Value) -> bool {
        self.is_object_like(value) || value.is_undefined() && !this.is_deleted()
    }

    /// The `new` classification of `function`, which the call target cache stores with the entry
    /// it fills for the function: `Base` for `inline_constructible`, `Derived` for
    /// `inline_derived_constructible`, otherwise `No`.
    pub(in crate::vm) fn construct_kind(
        function: &crate::bytecode::Function,
    ) -> super::super::ConstructKind {
        if Self::inline_constructible(function) {
            super::super::ConstructKind::Base
        } else if Self::inline_derived_constructible(function) {
            super::super::ConstructKind::Derived
        } else {
            super::super::ConstructKind::No
        }
    }

    pub(in crate::vm) fn construct_super_value(
        &mut self,
        p: &ResidualProgram,
        superclass: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if !self.is_constructable(superclass) {
            return Err(self.type_error(p, "superclass is not a constructor".into()));
        }
        let new_target_atom = self.runtime_atoms.new_target;
        let new_target = self
            .frames
            .len()
            .checked_sub(1)
            .and_then(|frame| self.dynamic_binding(self.frame_caller(frame), new_target_atom))
            .filter(|value| !value.is_undefined())
            .ok_or_else(|| {
                self.reference_error(p, "new.target is unavailable for super()".into())
            })?;
        self.construct_value_with_new_target(p, superclass, new_target, args)
    }
}
