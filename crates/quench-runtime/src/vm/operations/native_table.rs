//! The natives `Vm::call_native_table` runs, by domain. A route group answers `Some` for the
//! natives it lists and `None` for the rest, so each native reaches the one group that lists it.

use super::*;

#[path = "native_table/function_error.rs"]
mod function_error;
#[path = "native_table/intl_temporal.rs"]
mod intl_temporal;
#[path = "native_table/object_array.rs"]
mod object_array;

use intl_temporal::is_intl_temporal_native;

/// What a route group answers: `None` where the group does not list the native.
pub(super) type Routed = Option<Result<Value, JsError>>;

impl Vm {
    /// Tries the route groups in turn; the primitive natives take what none of them lists.
    pub(super) fn call_routed_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.call_realm_routes(p, native, this, args)
            .or_else(|| self.call_object_routes(p, native, this, args))
            .or_else(|| self.call_function_routes(p, native, this, args))
            .or_else(|| self.call_error_constructor_native(p, native, args))
            .or_else(|| self.call_host_control_native(p, native, args))
            .unwrap_or_else(|| self.call_primitive_native(p, native, this, args))
    }

    /// The realm, host, Intl, Date and RegExp routes.
    fn call_realm_routes(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        self.call_realm_installer_native(p, native)
            .or_else(|| self.call_constructor_installer_native(p, native))
            .or_else(|| self.call_intl_temporal_native(p, native, this, args))
            .or_else(|| self.call_realm_control_native(p, native, this, args))
            .or_else(|| self.call_requires_new_native(p, native))
            .or_else(|| self.call_host_native(p, native, this, args))
            .or_else(|| self.call_date_native(p, native, args))
            .or_else(|| self.call_date_getter_native(p, native, this, args))
            .or_else(|| self.call_date_setter_native(p, native, this, args))
            .or_else(|| self.call_date_string_native(p, native, this, args))
            .or_else(|| self.call_regexp_method_native(p, native, this, args))
            .or_else(|| self.call_regexp_symbol_native(p, native, this, args))
            .or_else(|| self.call_regexp_accessor_native(p, native, this, args))
    }

    /// The installers of the realm's `Math`, `Atomics`, `WebAssembly`, `Intl` and `Reflect`.
    fn call_realm_installer_native(&mut self, p: &ResidualProgram, native: Native) -> Routed {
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
            Native::IntlInitialize => {
                let (global, object_prototype) = (self.realm.globals, self.object_proto);
                Some(
                    crate::vm::layer_hooks::install_intl_for_realm(
                        self,
                        p,
                        global,
                        object_prototype,
                    )
                    .map(|()| Value::UNDEFINED),
                )
            }
            Native::ReflectInitialize => Some(self.install_reflect(p).map(|()| Value::UNDEFINED)),
            _ => None,
        }
    }

    /// The installers of the realm's `Proxy`, `WeakRef`, `FinalizationRegistry` and `DataView`.
    fn call_constructor_installer_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
    ) -> Routed {
        match native {
            Native::ProxyInitialize => Some(self.install_proxy(p).map(|()| Value::UNDEFINED)),
            Native::WeakRefInitialize => Some(self.install_weak_ref(p).map(|()| Value::UNDEFINED)),
            Native::FinalizationRegistryInitialize => Some(
                self.install_finalization_registry(p)
                    .map(|()| Value::UNDEFINED),
            ),
            Native::DataViewInitialize => {
                Some(self.install_data_view(p).map(|()| Value::UNDEFINED))
            }
            _ => None,
        }
    }

    /// The Intl and Temporal natives, which the layer hook serves.
    fn call_intl_temporal_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        is_intl_temporal_native(native)
            .then(|| crate::vm::layer_hooks::intl_temporal_call(self, p, native, this, args))
    }

    /// The realm-level natives: `IsHTMLDDA`, the `with` scope, `eval` and the collection and
    /// revocation natives.
    fn call_realm_control_native(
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
    fn call_requires_new_native(&mut self, p: &ResidualProgram, native: Native) -> Routed {
        match native {
            Native::Proxy => Some(Err(
                self.type_error(p, "Proxy must be called with new".into())
            )),
            Native::DataView => Some(Err(
                self.type_error(p, "DataView constructor requires new".into())
            )),
            Native::FinalizationRegistry => Some(Err(self.type_error(
                p,
                "Constructor FinalizationRegistry requires 'new'".into(),
            ))),
            Native::ArrayBuffer
            | Native::SharedArrayBuffer
            | Native::IntlPluralRules
            | Native::IntlSegmenter
            | Native::IntlDisplayNames
            | Native::IntlDurationFormat
            | Native::IntlListFormat => Some(Err(
                self.type_error(p, "constructor requires new".into())
            )),
            _ => None,
        }
    }

    /// The host natives: the WebAssembly host, the host function and the console writers.
    fn call_host_native(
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
            Native::Print => Some(self.console_write(
                p,
                args,
                crate::host::CapabilityId::WriteLine,
            )),
            Native::PrintError => Some(self.console_write(
                p,
                args,
                crate::host::CapabilityId::WriteErr,
            )),
            _ => None,
        }
    }

    /// The `Date` constructor, `Date.now`, `Date.parse` and `Date.UTC`.
    fn call_date_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::Date => Some(self.date_call()),
            Native::DateNow => Some(Ok(self.date_now())),
            Native::DateParse | Native::DateUTC => {
                Some(self.date_static_native(p, native, args))
            }
            _ => None,
        }
    }

    /// The `Date.prototype` getters.
    fn call_date_getter_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::DateGetTime
            | Native::DateValueOf
            | Native::DateGetTimezoneOffset
            | Native::DateGetFullYear
            | Native::DateGetMonth
            | Native::DateGetDate
            | Native::DateGetDay
            | Native::DateGetHours
            | Native::DateGetMinutes
            | Native::DateGetSeconds
            | Native::DateGetMilliseconds
            | Native::DateGetUTCFullYear
            | Native::DateGetUTCMonth
            | Native::DateGetUTCDate
            | Native::DateGetUTCDay
            | Native::DateGetUTCHours
            | Native::DateGetUTCMinutes
            | Native::DateGetUTCSeconds
            | Native::DateGetUTCMilliseconds
            | Native::DateGetYear => Some(self.date_native(p, native, this, args)),
            _ => None,
        }
    }

    /// The `Date.prototype` setters.
    fn call_date_setter_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::DateSetTime
            | Native::DateSetFullYear
            | Native::DateSetMonth
            | Native::DateSetUTCMonth
            | Native::DateSetDate
            | Native::DateSetUTCDate
            | Native::DateSetUTCFullYear
            | Native::DateSetHours
            | Native::DateSetMinutes
            | Native::DateSetSeconds
            | Native::DateSetMilliseconds
            | Native::DateSetUTCHours
            | Native::DateSetUTCMinutes
            | Native::DateSetUTCSeconds
            | Native::DateSetUTCMilliseconds
            | Native::DateSetYear => Some(self.date_native(p, native, this, args)),
            _ => None,
        }
    }

    /// The `Date.prototype` string conversions and `toJSON`, `toPrimitive` and `toTemporalInstant`.
    fn call_date_string_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Routed {
        match native {
            Native::DateToString
            | Native::DateToDateString
            | Native::DateToTimeString
            | Native::DateToUTCString
            | Native::DateToLocaleString
            | Native::DateToLocaleDateString
            | Native::DateToLocaleTimeString
            | Native::DateToISOString
            | Native::DateToJSON
            | Native::DateToPrimitive
            | Native::DateToTemporalInstant => Some(self.date_native(p, native, this, args)),
            _ => None,
        }
    }

    /// The `RegExp` constructor's methods that run without a symbol.
    fn call_regexp_method_native(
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
    fn call_regexp_symbol_native(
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
    fn call_regexp_accessor_native(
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
    fn call_error_constructor_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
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
    fn call_host_control_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Routed {
        native
            .is_host_control_native()
            .then(|| self.call_host(p, native, args))
    }
}
