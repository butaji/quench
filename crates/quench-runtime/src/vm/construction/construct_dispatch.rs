//! Function construction: construct dispatch.

use super::*;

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
            FunctionKind::Native(native) => matches!(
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
                    | Native::TypedArray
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
                    | Native::Map
                    | Native::Set
                    | Native::ShadowRealm
                    | Native::WeakMap
                    | Native::WeakSet
                    | Native::WeakRef
                    | Native::FinalizationRegistry
                    | Native::DisposableStack
                    | Native::AsyncDisposableStack
                    | Native::Date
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
                    | Native::IntlNumberFormat
                    | Native::IntlCollator
                    | Native::IntlPluralRules
                    | Native::IntlDateTimeFormat
                    | Native::IntlDisplayNames
                    | Native::IntlDurationFormat
                    | Native::IntlListFormat
                    | Native::IntlLocale
                    | Native::IntlRelativeTimeFormat
                    | Native::IntlSegmenter
                    | Native::Promise
                    | Native::Symbol
                    | Native::TemporalDuration
                    | Native::TemporalPlainTime
                    | Native::TemporalInstant
                    | Native::TemporalPlainDate
                    | Native::TemporalPlainDateTime
                    | Native::TemporalZonedDateTime
                    | Native::TemporalPlainMonthDay
                    | Native::TemporalPlainYearMonth
                    | Native::WasmModule
                    | Native::WasmInstance
                    | Native::WasmMemory
                    | Native::WasmTable
                    | Native::WasmGlobal
                    | Native::WasmTag
                    | Native::WasmCompileError
                    | Native::WasmLinkError
                    | Native::WasmRuntimeError
            ),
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
    /// (`Vm::stack_sites_in_lane`, frame-switches.md §5), or makes them frames where the walk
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
            |vm| {
                let _stack = vm.enter_stack()?;
                if matches!(vm.heap.get(callee), Some(Cell::Proxy { .. })) {
                    return vm.proxy_construct(p, callee, new_target, args);
                }
                if !vm.is_constructable(callee) {
                    return Err(vm.type_error(
                        p,
                        super::super::call_printer::NOT_CONSTRUCTOR_MESSAGE.into(),
                    ));
                }
                if !vm.is_constructable(new_target) {
                    return Err(vm.type_error(p, "newTarget is not a constructor".into()));
                }
                let (kind, derived_constructor) = match vm.heap.function(callee) {
                    Some(FunctionRecord { kind, .. }) => {
                        let derived = match kind {
                            FunctionKind::User(program_id, id) => {
                                vm.programs.get(*program_id).is_some_and(|program| {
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
                };
                if let FunctionKind::User(program_id, id) = kind {
                    let Some(program) = vm.programs.get(program_id) else {
                        return Err(
                            vm.type_error(p, "function belongs to an unavailable program".into())
                        );
                    };
                    let Some(function) = program.function_get(id as usize) else {
                        return Err(
                            vm.type_error(p, "function index is outside its program".into())
                        );
                    };
                    if !function.constructible {
                        return Err(vm.type_error(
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
                    if vm
                        .known_prototype_atom()
                        .is_some_and(|atom| vm.own_property(callee, atom).is_none())
                    {
                        return Err(JsError("arrow function is not a constructor".into()));
                    }
                }
                if let FunctionKind::Native(Native::FunctionBoundCall) = kind {
                    let env = match vm.heap.function(callee) {
                        Some(FunctionRecord { env, .. }) => *env,
                        _ => return Err(vm.type_error(p, "invalid bound function".into())),
                    };
                    let target_atom = vm.runtime_atoms.bound_target;
                    let args_atom = vm.runtime_atoms.bound_args;
                    let target = vm
                        .own_property(env, target_atom)
                        .ok_or_else(|| vm.type_error(p, "invalid bound function".into()))?;
                    let bound_args = vm
                        .own_property(env, args_atom)
                        .and_then(|value| {
                            vm.heap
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
                    return vm.construct_value_with_new_target(p, target, new_target, &arguments);
                }
                if let FunctionKind::Native(native) = kind
                    && native != Native::HostFunction
                {
                    let realm = vm.function_realm(p, callee)?;
                    let previous_global = vm.switch_realm_global(realm);
                    let result = vm.construct_native_with_new_target(p, native, args, new_target);
                    vm.switch_realm_global(previous_global);
                    let result = result?;
                    let result = if vm.intl_constructor_prototypes(native).is_none()
                        && !native.constructs_from_new_target()
                        && native != Native::Proxy
                        && !(native == Native::Object
                            && new_target == vm.native_value(Native::Object)
                            && args
                                .first()
                                .is_some_and(|value| !value.is_null() && !value.is_undefined()))
                    {
                        vm.set_constructed_prototype(p, result, new_target, native)?
                    } else {
                        result
                    };
                    // Object(value) can preserve an existing object or box a
                    // primitive through that primitive's own creation path.
                    let preserves_origin = native == Native::Object
                        && callee == new_target
                        && args
                            .first()
                            .is_some_and(|value| !value.is_null() && !value.is_undefined());
                    if native != Native::Proxy && !preserves_origin {
                        vm.capture_constructed_value(result, callee, callee == new_target);
                    }
                    return Ok(result);
                }
                let object = if derived_constructor {
                    Value::UNDEFINED
                } else {
                    let proto = vm.prototype_from_constructor(p, new_target)?;
                    let mut object = Self::empty_object(proto);
                    vm.capture_constructed_name(&mut object, callee, callee == new_target);
                    let start = object.shape();
                    let object = vm.heap.alloc_object(object);
                    // `callee`'s body runs next on it: its constant layout and the storage
                    // `new_target`'s receivers reach (`preshaped_receiver`).
                    vm.preshape_receiver(object, start, callee, new_target);
                    object
                };
                let previous_target = vm.construct_target;
                vm.set_construct_target(Some(ConstructionTarget { callee, new_target }));
                let result = if derived_constructor {
                    vm.call_user_for_construct(p, callee, args)
                        .map(|(value, this)| (value, Some(this)))
                } else {
                    vm.call_value(p, callee, object, args)
                        .map(|value| (value, None))
                };
                vm.set_construct_target(previous_target);
                let (result, this) = result?;
                if vm.is_object_like(result) {
                    return Ok(result);
                }
                if derived_constructor {
                    return vm.derived_construct_value(p, result, this.unwrap_or(Value::DELETED));
                }
                Ok(object)
            },
        )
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
