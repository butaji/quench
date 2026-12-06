//! Function construction: native construct.

use super::*;

/// The constructors whose fallback prototype is the `prototype` of a named global. Typed array
/// constructors and WASM errors are named by their own tables.
const CONSTRUCTOR_INTRINSIC_NAMES: &[(Native, &str)] = &[
    (Native::Object, "Object"),
    (Native::Function, "Function"),
    (Native::AsyncFunction, "AsyncFunction"),
    (Native::GeneratorFunction, "GeneratorFunction"),
    (Native::AsyncGeneratorFunction, "AsyncGeneratorFunction"),
    (Native::RegExp, "RegExp"),
    (Native::Number, "Number"),
    (Native::String, "String"),
    (Native::Iterator, "Iterator"),
    (Native::Boolean, "Boolean"),
    (Native::DataView, "DataView"),
    (Native::Date, "Date"),
    (Native::Promise, "Promise"),
    (Native::Error, "Error"),
    (Native::AggregateError, "AggregateError"),
    (Native::SuppressedError, "SuppressedError"),
    (Native::EvalError, "EvalError"),
    (Native::RangeError, "RangeError"),
    (Native::ReferenceError, "ReferenceError"),
    (Native::SyntaxError, "SyntaxError"),
    (Native::TypeError, "TypeError"),
    (Native::RealmTypeError, "TypeError"),
    (Native::URIError, "URIError"),
];

/// The global whose `prototype` a native constructor falls back to: a typed array kind's global,
/// a table entry, or a WASM error's global.
fn constructor_intrinsic_name(native: Native) -> Option<&'static str> {
    TypedArrayKind::of_constructor(native)
        .map(TypedArrayKind::name)
        .or_else(|| {
            CONSTRUCTOR_INTRINSIC_NAMES
                .iter()
                .find_map(|(variant, name)| (*variant == native).then_some(*name))
        })
        .or_else(|| {
            super::super::wasm_js::WASM_ERRORS
                .iter()
                .find_map(|(name, error)| (*error == native).then_some(*name))
        })
}

impl Vm {
    pub(in crate::vm) fn native_constructor_prototype(
        &mut self,
        p: &ResidualProgram,
        new_target: Value,
        native: Native,
    ) -> Result<Option<Value>, JsError> {
        let prototype_atom = self.prototype_atom();
        let prototype = self.constructor_prototype_value(p, new_target)?;
        if !prototype.is_null() && self.object_data(prototype).is_some() {
            return Ok(Some(prototype));
        }
        let Some(intrinsic) = constructor_intrinsic_name(native) else {
            return Ok(None);
        };
        let realm = self.function_realm(p, new_target)?;
        let prototype =
            self.intrinsic_constructor_prototype(p, native, intrinsic, realm, prototype_atom)?;
        if self.object_data(prototype).is_none() {
            return Ok(None);
        }
        Ok(Some(prototype))
    }

    /// The prototype a constructor takes when `new_target` has none: the realm's RegExp
    /// prototype, its builtin prototype, or the `prototype` of the global `intrinsic`.
    fn intrinsic_constructor_prototype(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        intrinsic: &str,
        realm: Value,
        prototype_atom: Atom,
    ) -> Result<Value, JsError> {
        if native == Native::RegExp {
            return Ok(self
                .realm
                .intrinsics
                .regexp_intrinsics
                .get(&realm)
                .map(|intrinsics| intrinsics.prototype)
                .unwrap_or(self.prototypes.regexp_proto));
        }
        if let Some(prototype) = self
            .realm
            .intrinsics
            .builtin_prototypes
            .get(&(realm, native))
            .copied()
        {
            return Ok(prototype);
        }
        let constructor_atom = self.intern_atom(intrinsic);
        let constructor = self.get_property(p, realm, constructor_atom)?;
        self.get_property(p, constructor, prototype_atom)
    }

    pub(in crate::vm) fn construct_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let new_target = self.native_value(native);
        self.construct_native_with_new_target(p, native, args, new_target)
    }

    pub(super) fn construct_native_with_new_target(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match TypedArrayKind::of_constructor(native) {
            Some(kind) => {
                let name = kind.name();
                self.construct_typed_array_with_new_target(p, args, kind, name, Some(new_target))
            }
            None => self.construct_core_native(p, native, args, new_target),
        }
    }

    /// The first route of the construct match: callables, the object model, and arrays. Every
    /// other native goes to `construct_data_native`.
    fn construct_core_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match native {
            Native::CallSiteConstructor => self.call_site_constructor(p),
            Native::AbstractModuleSource => {
                Err(self.type_error(p, "AbstractModuleSource cannot be constructed".into()))
            }
            Native::Function
            | Native::AsyncFunction
            | Native::GeneratorFunction
            | Native::AsyncGeneratorFunction => self.function_native(p, native, args),
            Native::Iterator if new_target == self.native_value(Native::Iterator) => Err(self
                .type_error(
                    p,
                    "Iterator constructor cannot be called or constructed".into(),
                )),
            Native::Iterator => Ok(self.object()),
            Native::Object => self.construct_object_native(args, new_target),
            Native::Proxy => self.construct_proxy_native(p, args),
            Native::Array => self.construct_array_native(p, args, new_target),
            _ => self.construct_data_native(p, native, args, new_target),
        }
    }

    /// `Object(value)` and `new Object(value)`: the argument itself when it is an object, a
    /// wrapper for other primitives, and a fresh object otherwise.
    fn construct_object_native(
        &mut self,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        if new_target != self.native_value(Native::Object) {
            return Ok(self.object());
        }
        if let Some(value) = args.first().copied() {
            if self.object_data(value).is_some() {
                return Ok(value);
            }
            if !value.is_null() && !value.is_undefined() {
                return self.box_object(value);
            }
        }
        Ok(self.object())
    }

    /// `new Proxy(target, handler)`: both must be objects; the proxy's kind follows its target.
    fn construct_proxy_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let target = args.first().copied().unwrap_or(Value::UNDEFINED);
        let handler = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        if !self.is_object_like(target) {
            return Err(self.type_error(p, "Proxy target must be an object".into()));
        }
        if !self.is_object_like(handler) {
            return Err(self.type_error(p, "Proxy handler must be an object".into()));
        }
        let kind = if self.is_constructable(target) {
            ProxyKind::Constructor
        } else if self.is_function(target) {
            ProxyKind::Callable
        } else {
            ProxyKind::Object
        };
        Ok(self.core.heap.alloc(Cell::Proxy {
            object: Box::new(crate::heap::Object::proxy(self.prototypes.object_proto)),
            kind,
            target,
            handler,
        }))
    }

    /// The second route: the abstract `TypedArray`, binary data, keyed collections, and realms.
    /// Every other native goes to `construct_stateful_native`.
    fn construct_data_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match native {
            Native::TypedArray => {
                Err(self.type_error(p, "TypedArray is an abstract constructor".into()))
            }
            Native::ArrayBuffer | Native::SharedArrayBuffer => {
                self.construct_buffer_native(p, native, args, new_target)
            }
            Native::DataView => self.construct_data_view_native(p, args),
            Native::BigInt => Err(self.type_error(p, "BigInt cannot be called with new".into())),
            Native::Map | Native::Set => {
                self.construct_collection_native(p, native, args, new_target)
            }
            Native::ShadowRealm => self.construct_shadow_realm(p, new_target),
            _ => self.construct_stateful_native(p, native, args, new_target),
        }
    }

    /// The third route: WASM JavaScript API constructors, weak and finalization records,
    /// disposable stacks, promises, regular expressions and dates. Every other native goes to
    /// `construct_value_native`.
    fn construct_stateful_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match native {
            #[cfg(feature = "wasm")]
            native if super::super::wasm_js::is_wasm_js_constructor(native) => {
                self.construct_wasm_js_routed(p, native, args)
            }
            Native::WeakMap | Native::WeakSet => {
                self.construct_weak_collection_native(p, native, args, new_target)
            }
            Native::WeakRef => self.construct_weak_ref_native(p, args, new_target),
            Native::FinalizationRegistry => {
                self.construct_finalization_registry_native(p, args, new_target)
            }
            Native::DisposableStack | Native::AsyncDisposableStack => {
                self.construct_disposable_stack_native(p, native, new_target)
            }
            Native::Promise => self.construct_promise(p, args),
            Native::RegExp => self.construct_regexp_native(p, args, Some(new_target)),
            Native::Date => self.date_construct_native(p, args, new_target),
            _ => self.construct_value_native(p, native, args, new_target),
        }
    }

    /// The value constructors: Intl and Temporal, `AggregateError` and `Symbol`. Every other
    /// native goes to `construct_error_or_wrapper_native`.
    fn construct_value_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match native {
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
            | Native::TemporalDuration
            | Native::TemporalPlainTime
            | Native::TemporalPlainDate
            | Native::TemporalPlainDateTime
            | Native::TemporalPlainMonthDay
            | Native::TemporalPlainYearMonth
            | Native::TemporalZonedDateTime
            | Native::TemporalInstant => super::super::layer_hooks::intl_temporal_construct(
                self, p, native, args, new_target,
            ),
            Native::AggregateError => self.construct_aggregate_error(p, args, new_target),
            Native::Symbol => Err(self.type_error(p, "Symbol is not a constructor".into())),
            _ => self.construct_error_or_wrapper_native(p, native, args, new_target),
        }
    }

    /// The error constructors and the primitive wrappers. Any other native is not constructible.
    fn construct_error_or_wrapper_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        match native {
            Native::Error
            | Native::SuppressedError
            | Native::EvalError
            | Native::RangeError
            | Native::ReferenceError
            | Native::SyntaxError
            | Native::TypeError
            | Native::URIError
            | Native::RealmTypeError
            | Native::WasmCompileError
            | Native::WasmLinkError
            | Native::WasmRuntimeError => {
                self.construct_error_with_new_target(p, native, args, new_target)
            }
            Native::String => self.construct_string_wrapper(p, args),
            Native::Number => self.construct_number_wrapper(p, args),
            Native::Boolean => self.construct_boolean_wrapper(args),
            _ => Err(JsError("native is not constructible".into())),
        }
    }

    /// `new String(value)`: the wrapper of the string the argument converts to.
    fn construct_string_wrapper(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = self.string_constructor_value(p, args)?;
        self.box_primitive_object(value)
    }

    /// `new Number(value)`: the wrapper of the argument's Number, a BigInt converted by value.
    fn construct_number_wrapper(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let argument = args.first().copied().unwrap_or_else(|| Value::number(0.0));
        let primitive = if self.is_object_like(argument) {
            self.to_primitive(p, argument, "number")?
        } else {
            argument
        };
        let number = match self.core.heap.get(primitive) {
            Some(Cell::BigInt(value)) => value.to_f64(),
            _ => self.to_number(p, primitive)?,
        };
        self.box_primitive_object(Value::number(number))
    }

    /// `new Boolean(value)`: the wrapper of the argument's truthiness.
    fn construct_boolean_wrapper(&mut self, args: &[Value]) -> Result<Value, JsError> {
        let value = if args
            .first()
            .copied()
            .is_some_and(|value| self.truthy(value))
        {
            Value::TRUE
        } else {
            Value::FALSE
        };
        self.box_primitive_object(value)
    }
}
