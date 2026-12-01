//! Function construction: native construct.

use super::*;

impl Vm {
    pub(in crate::vm) fn native_constructor_prototype(
        &mut self,
        p: &ResidualProgram,
        new_target: Value,
        native: Native,
    ) -> Result<Option<Value>, JsError> {
        let prototype_atom = self.prototype_atom();
        let prototype = self.constructor_prototype_value(p, new_target)?;
        let prototype = if prototype.is_null() || self.object_data(prototype).is_none() {
            let Some(intrinsic) = TypedArrayKind::of_constructor(native)
                .map(TypedArrayKind::name)
                .or_else(|| match native {
                    Native::Object => Some("Object"),
                    Native::Function => Some("Function"),
                    Native::AsyncFunction => Some("AsyncFunction"),
                    Native::GeneratorFunction => Some("GeneratorFunction"),
                    Native::AsyncGeneratorFunction => Some("AsyncGeneratorFunction"),
                    Native::RegExp => Some("RegExp"),
                    Native::Number => Some("Number"),
                    Native::String => Some("String"),
                    Native::Iterator => Some("Iterator"),
                    Native::Boolean => Some("Boolean"),
                    Native::DataView => Some("DataView"),
                    Native::Date => Some("Date"),
                    Native::Promise => Some("Promise"),
                    Native::Error => Some("Error"),
                    Native::AggregateError => Some("AggregateError"),
                    Native::SuppressedError => Some("SuppressedError"),
                    Native::EvalError => Some("EvalError"),
                    Native::RangeError => Some("RangeError"),
                    Native::ReferenceError => Some("ReferenceError"),
                    Native::SyntaxError => Some("SyntaxError"),
                    Native::TypeError | Native::RealmTypeError => Some("TypeError"),
                    Native::URIError => Some("URIError"),
                    native => super::super::wasm_js::WASM_ERRORS
                        .iter()
                        .find_map(|(name, error)| (*error == native).then_some(*name)),
                })
            else {
                return Ok(None);
            };
            let realm = self.function_realm(p, new_target)?;
            let prototype = if native == Native::RegExp {
                self.realm
                    .intrinsics
                    .regexp_intrinsics
                    .get(&realm)
                    .map(|intrinsics| intrinsics.prototype)
                    .unwrap_or(self.regexp_proto)
            } else if let Some(prototype) = self
                .realm
                .intrinsics
                .builtin_prototypes
                .get(&(realm, native))
                .copied()
            {
                prototype
            } else {
                let constructor_atom = self.intern_atom(intrinsic);
                let constructor = self.get_property(p, realm, constructor_atom)?;
                self.get_property(p, constructor, prototype_atom)?
            };
            if self.object_data(prototype).is_none() {
                return Ok(None);
            }
            prototype
        } else {
            prototype
        };
        Ok(Some(prototype))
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
        if let Some(kind) = TypedArrayKind::of_constructor(native) {
            let name = kind.name();
            return self.construct_typed_array_with_new_target(
                p,
                args,
                kind,
                name,
                Some(new_target),
            );
        }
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
            Native::Object => {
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
            Native::Proxy => {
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
                Ok(self.heap.alloc(Cell::Proxy {
                    object: Box::new(crate::heap::Object::proxy(self.object_proto)),
                    kind,
                    target,
                    handler,
                }))
            }
            Native::Array => self.construct_array_native(p, args, new_target),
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
            Native::String => {
                let value = self.string_constructor_value(p, args)?;
                self.box_primitive_object(value)
            }
            Native::Number => {
                let argument = args.first().copied().unwrap_or_else(|| Value::number(0.0));
                let primitive = if self.is_object_like(argument) {
                    self.to_primitive(p, argument, "number")?
                } else {
                    argument
                };
                let number = match self.heap.get(primitive) {
                    Some(Cell::BigInt(value)) => value.to_f64(),
                    _ => self.to_number(p, primitive)?,
                };
                let value = Value::number(number);
                self.box_primitive_object(value)
            }
            Native::Boolean => {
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
            _ => Err(JsError("native is not constructible".into())),
        }
    }
}
