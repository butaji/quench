use super::*;

impl Vm {
    pub(super) fn call_native_data(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::DataViewInitialize => self.install_data_view(p).map(|()| Value::UNDEFINED),
            Native::TemporalInitialize
            | Native::IntlNumberFormat
            | Native::IntlNumberFormatSupportedLocalesOf
            | Native::IntlDisplayNamesSupportedLocalesOf
            | Native::IntlNumberFormatFormatGetter
            | Native::IntlNumberFormatFormat
            | Native::IntlNumberFormatFormatToParts
            | Native::IntlNumberFormatFormatRange
            | Native::IntlNumberFormatFormatRangeToParts
            | Native::IntlNumberFormatResolvedOptions
            | Native::IntlPluralRulesSupportedLocalesOf
            | Native::IntlPluralRulesSelect
            | Native::IntlPluralRulesSelectRange
            | Native::IntlPluralRulesResolvedOptions
            | Native::IntlGetCanonicalLocales
            | Native::IntlSupportedValuesOf
            | Native::IntlLocale
            | Native::IntlLocaleToString
            | Native::IntlLocaleMaximize
            | Native::IntlLocaleMinimize
            | Native::IntlLocaleGetCalendars
            | Native::IntlLocaleGetCollations
            | Native::IntlLocaleGetHourCycles
            | Native::IntlLocaleGetNumberingSystems
            | Native::IntlLocaleGetTimeZones => super::super::layer_hooks::intl_temporal_call(self, p, native, this, args),
            _ => self.call_native_intl_1(p, native, this, args),
        }
    }

    pub(super) fn call_native_abstract(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::AbstractModuleSourceToStringTag => {
                Ok(self.abstract_module_source_to_string_tag(this))
            }
            Native::WithEnter => {
                let value = args.first().copied().unwrap_or(Value::UNDEFINED);
                if value.is_null() || value.is_undefined() {
                    return Err(self.type_error(p, "cannot convert nullish value to object".into()));
                }
                let object = self.box_object(value)?;
                self.with_stack.push(object);
                self.enter_with_scope();
                Ok(Value::UNDEFINED)
            }
            Native::WithExit => {
                self.with_stack.pop();
                Ok(Value::UNDEFINED)
            }
            Native::Eval => self.eval_native(p, args),
            Native::EvalScript => self.eval_script_native(p, args),
            Native::CollectGarbage => {
                self.collect_now(p);
                Ok(Value::UNDEFINED)
            }
            Native::ProxyRevocable => self.proxy_revocable(p, args),
            _ => self.call_native_array_1(p, native, this, args),
        }
    }

    pub(super) fn call_native_array_1(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ArrayBuffer | Native::SharedArrayBuffer => {
                Err(self.type_error(p, "constructor requires new".into()))
            }
            #[cfg(feature = "wasm")]
            Native::WasmHost => self.call_wasm_host(args),
            #[cfg(not(feature = "wasm"))]
            Native::WasmHost => Err(self.type_error(p, "WebAssembly is unavailable in this build".into())),
            Native::HostFunction => self.call_host_function(this, args),
            Native::Print => self.console_write(p, args, CapabilityId::WriteLine),
            Native::PrintError => self.console_write(p, args, CapabilityId::WriteErr),
            Native::Date => self.date_call(),
            Native::IntlPluralRules => Err(self.type_error(p, "constructor requires new".into())),
            Native::IntlSegmenter => Err(self.type_error(p, "constructor requires new".into())),
            _ => self.call_native_intl_3(p, native, this, args),
        }
    }

    pub(super) fn call_native_date_1(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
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
            | Native::DateGetYear
            | Native::DateSetTime
            | Native::DateSetFullYear
            | Native::DateSetMonth
            | Native::DateSetUTCMonth
            | Native::DateSetDate => self.date_native(p, native, this, args),
            _ => self.call_native_date_2(p, native, this, args),
        }
    }

    pub(super) fn call_native_date_2(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::DateSetUTCDate
            | Native::DateSetUTCFullYear
            | Native::DateSetHours
            | Native::DateSetMinutes
            | Native::DateSetSeconds
            | Native::DateSetMilliseconds
            | Native::DateSetUTCHours
            | Native::DateSetUTCMinutes
            | Native::DateSetUTCSeconds
            | Native::DateSetUTCMilliseconds
            | Native::DateSetYear
            | Native::DateToString
            | Native::DateToDateString
            | Native::DateToTimeString
            | Native::DateToUTCString
            | Native::DateToLocaleString
            | Native::DateToLocaleDateString
            | Native::DateToLocaleTimeString
            | Native::DateToISOString
            | Native::DateToJSON
            | Native::DateToPrimitive
            | Native::DateToTemporalInstant => self.date_native(p, native, this, args),
            Native::DateParse | Native::DateUTC => self.date_static_native(p, native, args),
            Native::RegExpCompile => self.regexp_compile_native(p, this, args),
            Native::RegExpExec => self.regexp_builtin_exec(p, this, args),
            Native::RegExpTest => self.regexp_test(p, this, args),
            Native::RegExpEscape => self.regexp_escape_native(p, args),
            Native::RegExpSymbolMatch => self.regexp_symbol_match(p, this, args),
            Native::RegExpSymbolSearch => self.regexp_symbol_search(p, this, args),
            _ => self.call_native_reg_1(p, native, this, args),
        }
    }

    pub(super) fn call_native_reg_1(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::RegExpSymbolReplace => self.regexp_symbol_replace(p, this, args),
            Native::RegExpSymbolMatchAll => self.regexp_symbol_match_all(p, this, args),
            Native::RegExpSymbolSplit => self.regexp_symbol_split(p, this, args),
            Native::RegExpToString => self.regexp_to_string_native(p, this),
            Native::RegExpSpecies => Ok(this),
            Native::RegExpLegacyGetter => self.regexp_legacy_getter_native(p, this),
            Native::RegExpLegacySetter => self.regexp_legacy_setter_native(p, this, args),
            Native::RegExpGlobal
            | Native::RegExpIgnoreCase
            | Native::RegExpMultiline
            | Native::RegExpDotAll
            | Native::RegExpUnicode
            | Native::RegExpUnicodeSets
            | Native::RegExpSticky
            | Native::RegExpHasIndices => self.regexp_flag_native(p, native, this),
            Native::RegExpSource => self.regexp_slot_native(p, native, this),
            _ => self.call_native_reg_2(p, native, this, args),
        }
    }

    pub(super) fn call_native_reg_2(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::RegExpFlags => self.regexp_flags_native(p, this),
            Native::ObjectPrototypeHasOwnProperty | Native::ObjectPrototypePropertyIsEnumerable => {
                let key_value =
                    self.to_property_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                let receiver = self.box_object_or_type_error(p, this)?;
                let found = match self.own_property_enumerable(p, receiver, key_value)? {
                    Some(enumerable) => {
                        native == Native::ObjectPrototypeHasOwnProperty || enumerable
                    }
                    None => false,
                };
                Ok(if found { Value::TRUE } else { Value::FALSE })
            }
            _ => self.call_native_object_1(p, native, this, args),
        }
    }

    pub(super) fn call_native_object_1(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ObjectPrototypeLookupGetter | Native::ObjectPrototypeLookupSetter => {
                self.require_object_coercible(p, this)?;
                let key =
                    self.to_property_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                let mut object = self.box_object(this)?;
                loop {
                    let descriptor = self.object_get_own_property_descriptor(p, &[object, key])?;
                    if !descriptor.is_undefined() {
                        let field =
                            self.intern_atom(if native == Native::ObjectPrototypeLookupGetter {
                                "get"
                            } else {
                                "set"
                            });
                        return self.get_property(p, descriptor, field);
                    }
                    object = self.object_get_prototype_of(p, object)?;
                    if object.is_null() {
                        return Ok(Value::UNDEFINED);
                    }
                }
            }
            Native::ObjectPrototypeDefineGetter | Native::ObjectPrototypeDefineSetter => {
                self.object_prototype_define_accessor(p, native, this, args)
            }
            Native::ObjectPrototypeToString => self.object_prototype_to_string(p, this),
            _ => self.call_native_object_2(p, native, this, args),
        }
    }

    pub(super) fn call_native_object_2(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ObjectPrototypeProtoGetter => {
                self.require_object_coercible(p, this)?;
                let object = self.box_object(this)?;
                self.object_get_prototype_of(p, object)
            }
            Native::ObjectPrototypeProtoSetter => {
                self.require_object_coercible(p, this)?;
                let proto = args.first().copied().unwrap_or(Value::UNDEFINED);
                if self.is_object_like(this)
                    && (proto.is_null() || self.object_data(proto).is_some())
                {
                    self.object_set_prototype_of(p, this, proto)?;
                }
                Ok(Value::UNDEFINED)
            }
            Native::ObjectPrototypeToLocaleString => {
                self.object_prototype_to_locale_string(p, this)
            }
            Native::ObjectPrototypeValueOf => self.box_object(this).map_err(|_| {
                self.type_error(
                    p,
                    "Object.prototype.valueOf called on null or undefined".into(),
                )
            }),
            _ => self.call_native_object_3(p, native, this, args),
        }
    }

    pub(super) fn call_native_object_3(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ObjectPrototypeIsPrototypeOf => {
                let target = args.first().copied().unwrap_or(Value::UNDEFINED);
                if self.object_data(target).is_none() {
                    return Ok(Value::FALSE);
                }
                let prototype = self.box_object(this)?;
                let mut current = target;
                let mut found = false;
                while self.is_object_like(current) {
                    current = self.object_get_prototype_of(p, current)?;
                    if current == prototype {
                        found = true;
                        break;
                    }
                    if current.is_null() {
                        break;
                    }
                }
                Ok(if found { Value::TRUE } else { Value::FALSE })
            }
            _ => self.call_native_reflect(p, native, this, args),
        }
    }
}
