use super::*;

#[quench_macros::ext(IntlDatetimeFormatVm)]
impl Vm {
    /// The `Intl.DateTimeFormat` constructor of the current realm, after the intrinsics are set up.
    fn date_time_constructor(&mut self, p: &ResidualProgram) -> Result<Value, JsError> {
        self.ensure_intl_intrinsics(p)?;
        self.core
            .realm
            .intrinsics
            .intl_datetime_format_constructors
            .get(&self.core.realm.globals)
            .copied()
            .ok_or_else(|| JsError("Intl.DateTimeFormat intrinsic is not installed".into()))
    }

    fn date_time_formatter(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        locale: String,
        options: (bool, bool, Value),
    ) -> Result<Value, JsError> {
        let prototype_atom = self.prototype_atom();
        let prototype = self.get_property(p, constructor, prototype_atom)?;
        let formatter = self.allocate_object(Self::empty_object(prototype));
        let locale = self
            .date_time_option(options.2, "\0locale")
            .and_then(|value| self.string_value(value))
            .unwrap_or(locale);
        let locale = self.allocate_string(locale.into());
        self.set_date_time_slot(formatter, DATE_TIME_FORMAT_OPTIONS_SLOT, locale)?;
        self.store_formatter_flags(formatter, options)?;
        Ok(formatter)
    }

    /// The date flag, time flag and resolved options slots of a formatter.
    fn store_formatter_flags(
        &mut self,
        formatter: Value,
        options: (bool, bool, Value),
    ) -> Result<(), JsError> {
        let date = if options.0 { Value::TRUE } else { Value::FALSE };
        self.set_date_time_slot(formatter, DATE_TIME_FORMAT_DATE_SLOT, date)?;
        let time = if options.1 { Value::TRUE } else { Value::FALSE };
        self.set_date_time_slot(formatter, DATE_TIME_FORMAT_TIME_SLOT, time)?;
        self.set_date_time_slot(formatter, DATE_TIME_FORMAT_RESOLVED_SLOT, options.2)
    }

    fn date_time_format_to_parts(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if self.date_time_locale(this).is_none() {
            return Err(self.type_error(p, "incompatible DateTimeFormat receiver".into()));
        }
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let fields = self.date_time_fields_for_value(p, this, value)?;
        let options = self.date_time_part_options(this, &fields);
        let parts = self
            .localize_date_time_parts(this, intl_datetime_parts::format_parts(&fields, &options));
        self.date_time_parts_array(parts)
    }

    fn unwrap_date_time_format_receiver(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<Value, JsError> {
        if self.date_time_locale(receiver).is_some() {
            return Ok(receiver);
        }
        let Some(realm) = self.intl_datetime_format_receiver_realm(p, receiver)? else {
            return Err(self.type_error(p, "incompatible DateTimeFormat receiver".into()));
        };
        let symbol = self
            .core
            .realm
            .intrinsics
            .intl_datetime_format_fallback_symbols[&realm];
        let fallback = self.get_index(p, receiver, symbol)?;
        if self.date_time_locale(fallback).is_some() {
            Ok(fallback)
        } else {
            Err(self.type_error(p, "incompatible DateTimeFormat receiver".into()))
        }
    }

    fn intl_datetime_format_receiver_realm(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<Option<Value>, JsError> {
        let mut prototype = self.object_get_prototype_of(p, receiver)?;
        while !prototype.is_null() {
            if let Some(realm) = self
                .realm
                .intrinsics
                .intl_datetime_format_prototypes
                .iter()
                .find_map(|(realm, candidate)| (*candidate == prototype).then_some(*realm))
            {
                return Ok(Some(realm));
            }
            prototype = self.object_get_prototype_of(p, prototype)?;
        }
        Ok(None)
    }

    fn date_time_format_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        if self.date_time_locale(this).is_none() {
            return Err(self.type_error(p, "incompatible DateTimeFormat receiver".into()));
        }
        if let Some(bound) = self.date_time_slot(this, DATE_TIME_FORMAT_BOUND_SLOT) {
            return Ok(bound);
        }
        let function = self.native_with_realm(
            Native::IntlDateTimeFormatFormat,
            Value::NULL,
            self.core.realm.globals,
        );
        let bound = self.bind_function(p, function, &[this])?;
        self.override_builtin_function_name(bound, "")?;
        self.set_date_time_slot(this, DATE_TIME_FORMAT_BOUND_SLOT, bound)?;
        Ok(bound)
    }

    fn date_time_format(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(_locale) = self.date_time_locale(this) else {
            return Err(self.type_error(p, "incompatible DateTimeFormat receiver".into()));
        };
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let fields = self.date_time_fields_for_value(p, this, value)?;
        let text = self.format_intl_date_time(this, fields);
        Ok(self.allocate_string(text.into()))
    }

    /// Makes a receiver that a fallback formatter stands in for share the formatter's slots,
    /// then stores the fallback under the realm's fallback symbol.
    fn chain_date_time_format(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        formatter: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots([receiver, formatter], |vm| {
            if !vm.is_object_like(receiver) {
                return Ok(formatter);
            }
            let Some(realm) = vm.intl_datetime_format_receiver_realm(p, receiver)? else {
                return Ok(formatter);
            };
            let fallback = if vm.date_time_locale(receiver).is_some() {
                receiver
            } else {
                vm.copy_formatter_slots(receiver, formatter)?;
                formatter
            };
            let symbol = vm
                .core
                .realm
                .intrinsics
                .intl_datetime_format_fallback_symbols[&realm];
            vm.set_symbol_property(receiver, symbol, fallback)?;
            vm.set_property_attributes(
                receiver,
                PropertyKey::symbol(symbol),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
            Ok(receiver)
        })
    }

    fn copy_formatter_slots(&mut self, receiver: Value, formatter: Value) -> Result<(), JsError> {
        for slot in [
            DATE_TIME_FORMAT_OPTIONS_SLOT,
            DATE_TIME_FORMAT_DATE_SLOT,
            DATE_TIME_FORMAT_TIME_SLOT,
            DATE_TIME_FORMAT_RESOLVED_SLOT,
        ] {
            if let Some(value) = self.date_time_slot(formatter, slot) {
                self.set_date_time_slot(receiver, slot, value)?;
            }
        }
        Ok(())
    }

    fn date_time_parts_array(&mut self, parts: Vec<(String, String)>) -> Result<Value, JsError> {
        let parts = parts
            .into_iter()
            .map(|(kind, value)| (kind, value, None))
            .collect();
        self.date_time_parts_array_with_sources(parts)
    }

    fn date_time_parts_array_with_sources(
        &mut self,
        parts: Vec<(String, String, Option<String>)>,
    ) -> Result<Value, JsError> {
        let mut entries = Vec::with_capacity(parts.len());
        for (kind, value, source) in parts {
            let entry = self.allocate_object(Self::empty_object(self.prototypes.object_proto));
            let kind = self.allocate_string(kind.into());
            let value = self.allocate_string(value.into());
            self.set_date_time_property(entry, "type", kind)?;
            self.set_date_time_property(entry, "value", value)?;
            if let Some(source) = source {
                let source = self.allocate_string(source.into());
                self.set_date_time_property(entry, "source", source)?;
            }
            entries.push(entry);
        }
        Ok(
            self.allocate_array(quench_runtime::library_surface::ArrayObject::new(
                Self::empty_object(self.prototypes.array_proto),
                entries,
            )),
        )
    }
}
