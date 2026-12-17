//! The natives no family lists (`FAMILY_ROUTES`), by domain. A route answers `Some` for the
//! natives it lists and `None` for the rest, so each native reaches the first route that lists it.

use super::*;

mod function_error;
mod object_array;

/// What a route answers: `None` where the route does not list the native.
pub(in crate::vm) type Routed = Option<Result<Value, JsError>>;

/// The routes of the natives no family lists (`FAMILY_ROUTES`), in precedence order; the
/// primitive route, last, lists every native.
pub(super) const TABLE_ROUTES: &[Route] = &[
    Vm::call_string_function_native,
    Vm::call_realm_installer_native,
    Vm::call_constructor_installer_native,
    Vm::call_intl_temporal_native,
    Vm::call_realm_control_native,
    Vm::call_requires_new_native,
    Vm::call_host_native,
    Vm::call_date_native,
    Vm::call_date_method_native,
    Vm::call_regexp_method_native,
    Vm::call_regexp_symbol_native,
    Vm::call_regexp_accessor_native,
    Vm::call_object_prototype_route,
    Vm::call_object_proto_accessor_native,
    Vm::call_reflect_route,
    Vm::call_json_global_native,
    Vm::call_array_mutator_native,
    Vm::call_array_query_native,
    Vm::call_array_indexed_native,
    Vm::call_array_modern_native,
    Vm::call_array_iterator_native,
    Vm::call_array_buffer_native,
    Vm::call_array_buffer_accessor_native,
    Vm::call_typed_array_native,
    Vm::call_function_native,
    Vm::call_number_symbol_native,
    Vm::call_constructor_native,
    Vm::call_error_native,
    Vm::call_call_site_native,
    Vm::call_error_constructor_native,
    Vm::call_host_control_native,
    Vm::call_primitive_route,
];

impl Vm {
    /// The installers of the realm's `Math`, `Atomics`, `WebAssembly`, `Intl` and `Reflect`.
    pub(super) fn call_realm_installer_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        _this: Value,
        _args: &[Value],
    ) -> Routed {
        match native {
            Native::MathInitialize => Some(self.install_math(p).map(|()| Value::UNDEFINED)),
            Native::AtomicsInitialize => Some(self.install_atomics(p).map(|()| Value::UNDEFINED)),
            #[cfg(feature = "wasm")]
            Native::WebAssemblyInitialize => Some(
                self.install_webassembly_routed(p)
                    .map(|()| Value::UNDEFINED),
            ),
            #[cfg(not(feature = "wasm"))]
            Native::WebAssemblyInitialize => Some(Err(
                self.type_error(p, "WebAssembly is unavailable in this build".into())
            )),
            Native::IntlInitialize | Native::JsonInitialize => {
                self.call_realm_global_installer(p, native)
            }
            Native::ReflectInitialize => Some(self.install_reflect(p).map(|()| Value::UNDEFINED)),
            _ => None,
        }
    }

    /// The installers that take the realm's global object: `Intl` and `JSON`.
    fn call_realm_global_installer(&mut self, p: &ResidualProgram, native: Native) -> Routed {
        let (global, object_prototype) = (self.realm.globals, self.proto.object);
        match native {
            Native::IntlInitialize => Some(
                crate::vm::layer_hooks::install_intl_for_realm(self, p, global, object_prototype)
                    .map(|()| Value::UNDEFINED),
            ),
            Native::JsonInitialize => Some(
                self.install_json_for_realm(p, global)
                    .map(|()| Value::UNDEFINED),
            ),
            _ => None,
        }
    }

    /// The installers of the realm's `Proxy`, `WeakRef`, `FinalizationRegistry` and `DataView`.
    pub(super) fn call_constructor_installer_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        _this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::RegExpLegacyInitialize => {
                Some(self.build_regexp_legacy_accessors(p, args).map(|()| Value::UNDEFINED))
            }
            Native::TypedArrayKindInitialize => {
                Some(self.install_typed_array_kind_named(p, args).map(|()| Value::UNDEFINED))
            }
            Native::ProxyInitialize => Some(self.install_proxy(p).map(|()| Value::UNDEFINED)),
            Native::WeakConstructorInitialize => {
                Some(self.install_weak_constructor(p, args).map(|()| Value::UNDEFINED))
            }
            Native::FinalizationRegistryInitialize => Some(
                self.install_finalization_registry(p)
                    .map(|()| Value::UNDEFINED),
            ),
            Native::DataViewInitialize => {
                Some(self.install_data_view(p).map(|()| Value::UNDEFINED))
            }
            Native::DateInitialize => Some(self.install_date(p).map(|()| Value::UNDEFINED)),
            _ => None,
        }
    }

    /// The Intl and Temporal natives, which the layer hook serves.
    pub(super) fn call_intl_temporal_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        native
            .is_intl_temporal()
            .then(|| crate::vm::layer_hooks::intl_temporal_call(self, p, native, this, args))
    }

    /// The realm-level natives: `IsHTMLDDA`, the `with` scope, `eval` and the collection and
    /// revocation natives.
    pub(super) fn call_realm_control_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::IsHTMLDDA => Some(Ok(Value::NULL)),
            Native::AbstractModuleSourceToStringTag => {
                Some(Ok(self.abstract_module_source_to_string_tag(this)))
            }
            Native::WithEnter => Some(self.with_enter(p, args)),
            Native::WithExit => {
                self.with_stack.pop();
                Some(Ok(Value::UNDEFINED))
            }
            Native::Eval => Some(self.eval_native(p, args)),
            Native::EvalScript => Some(self.eval_script_native(p, args)),
            Native::CollectGarbage => {
                self.collect_now(p);
                Some(Ok(Value::UNDEFINED))
            }
            Native::ProxyRevocable => Some(self.proxy_revocable(p, args)),
            _ => None,
        }
    }

    /// `with (value)`: the object `value` becomes the innermost `with` scope; nullish throws.
    fn with_enter(&mut self, p: &ResidualProgram, args: &[Value]) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        if value.is_null() || value.is_undefined() {
            return Err(self.type_error(p, "cannot convert nullish value to object".into()));
        }
        let object = self.box_object(value)?;
        self.with_stack.push(object);
        self.enter_with_scope();
        Ok(Value::UNDEFINED)
    }

    /// The constructors that throw when called without `new`.
    pub(super) fn call_requires_new_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        _this: Value,
        _args: &[Value],
    ) -> Routed {
        match native {
            Native::Proxy => Some(Err(
                self.type_error(p, "Proxy must be called with new".into())
            )),
            Native::DataView => Some(Err(
                self.type_error(p, "DataView constructor requires new".into())
            )),
            Native::FinalizationRegistry => Some(Err(
                self.type_error(p, "Constructor FinalizationRegistry requires 'new'".into())
            )),
            Native::ArrayBuffer
            | Native::SharedArrayBuffer
            | Native::IntlPluralRules
            | Native::IntlSegmenter
            | Native::IntlDisplayNames
            | Native::IntlDurationFormat
            | Native::IntlListFormat => {
                Some(Err(self.type_error(p, "constructor requires new".into())))
            }
            _ => None,
        }
    }

    /// The host natives: the WebAssembly host, the host function and the console writers.
    pub(super) fn call_host_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            #[cfg(feature = "wasm")]
            Native::WasmHost => Some(self.call_wasm_host(args)),
            #[cfg(not(feature = "wasm"))]
            Native::WasmHost => Some(Err(
                self.type_error(p, "WebAssembly is unavailable in this build".into())
            )),
            Native::HostFunction => Some(self.call_host_function(this, args)),
            Native::Print => {
                Some(self.console_write(p, args, crate::host::CapabilityId::WriteLine))
            }
            Native::PrintError => {
                Some(self.console_write(p, args, crate::host::CapabilityId::WriteErr))
            }
            _ => None,
        }
    }

    /// The `Date` constructor, `Date.now`, `Date.parse` and `Date.UTC`.
    pub(super) fn call_date_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        _this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::Date => Some(self.date_call()),
            Native::DateNow => Some(Ok(self.date_now())),
            Native::DateParse | Native::DateUTC => Some(self.date_static_native(p, native, args)),
            _ => None,
        }
    }

    /// The methods of `Date.prototype`: getters, setters and string conversions.
    pub(super) fn call_date_method_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        native
            .is_date_method()
            .then(|| self.date_native(p, native, this, args))
    }

    /// The `RegExp` constructor's methods that run without a symbol.
    pub(super) fn call_regexp_method_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::RegExpCompile => Some(self.regexp_compile_native(p, this, args)),
            Native::RegExpExec => Some(self.regexp_builtin_exec(p, this, args)),
            Native::RegExpTest => Some(self.regexp_test(p, this, args)),
            Native::RegExpEscape => Some(self.regexp_escape_native(p, args)),
            _ => None,
        }
    }

    /// The `RegExp.prototype[Symbol.*]` methods and `toString`.
    pub(super) fn call_regexp_symbol_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::RegExpSymbolMatch => Some(self.regexp_symbol_match(p, this, args)),
            Native::RegExpSymbolSearch => Some(self.regexp_symbol_search(p, this, args)),
            Native::RegExpSymbolReplace => Some(self.regexp_symbol_replace(p, this, args)),
            Native::RegExpSymbolMatchAll => Some(self.regexp_symbol_match_all(p, this, args)),
            Native::RegExpSymbolSplit => Some(self.regexp_symbol_split(p, this, args)),
            Native::RegExpToString => Some(self.regexp_to_string_native(p, this)),
            _ => None,
        }
    }

    /// The `RegExp` species, legacy statics, flag getters, `source` and `flags`.
    pub(super) fn call_regexp_accessor_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::RegExpSpecies => Some(Ok(this)),
            Native::RegExpLegacyGetter => Some(self.regexp_legacy_getter_native(p, this)),
            Native::RegExpLegacySetter => Some(self.regexp_legacy_setter_native(p, this, args)),
            Native::RegExpGlobal
            | Native::RegExpIgnoreCase
            | Native::RegExpMultiline
            | Native::RegExpDotAll
            | Native::RegExpUnicode
            | Native::RegExpUnicodeSets
            | Native::RegExpSticky
            | Native::RegExpHasIndices => Some(self.regexp_flag_native(p, native, this)),
            Native::RegExpSource => Some(self.regexp_slot_native(p, native, this)),
            Native::RegExpFlags => Some(self.regexp_flags_native(p, this)),
            _ => None,
        }
    }

    /// The error constructors, which construct with the active native callable as the new target.
    pub(super) fn call_error_constructor_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        _this: Value,
        args: &[Value],
    ) -> Routed {
        if !native.is_error_constructor() {
            return None;
        }
        let callee = self
            .active_native_callable()
            .unwrap_or_else(|| self.native_value(native));
        Some(self.construct_value_with_new_target(p, callee, callee, args))
    }

    /// The natives the host runs itself (`Vm::call_host`).
    pub(super) fn call_host_control_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        _this: Value,
        args: &[Value],
    ) -> Routed {
        native
            .is_host_control_native()
            .then(|| self.call_host(p, native, args))
    }
}
