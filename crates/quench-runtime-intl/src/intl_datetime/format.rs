use super::*;

#[quench_macros::ext(IntlDatetimeFormatVm)]
impl Vm {
    /// The `Intl.DateTimeFormat` constructor of the current realm, after the intrinsics are set up.
    fn date_time_constructor(&mut self, p: &ResidualProgram) -> Result<Value, JsError> {
        self.ensure_intl_constructor(p, Native::IntlDateTimeFormat)?;
        self.realm.intrinsics.intl_required(
            self.realm.globals,
            IntlIntrinsic::DateTimeFormatConstructor,
            "Intl.DateTimeFormat",
        )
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
        self.set_hidden_value(formatter, HiddenSlot::DateTimeFormatOptions, locale)?;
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
        self.set_hidden_value(formatter, HiddenSlot::DateTimeFormatDate, date)?;
        let time = if options.1 { Value::TRUE } else { Value::FALSE };
        self.set_hidden_value(formatter, HiddenSlot::DateTimeFormatTime, time)?;
        self.set_hidden_value(formatter, HiddenSlot::DateTimeFormatResolved, options.2)
    }

    pub(super) fn date_time_format_to_parts(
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

    pub(super) fn unwrap_date_time_format_receiver(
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
        let symbol = self.realm.intrinsics.intl_required(
            realm,
            IntlIntrinsic::DateTimeFormatFallbackSymbol,
            "Intl.DateTimeFormat fallback symbol",
        )?;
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
                .intl_realm_for(IntlIntrinsic::DateTimeFormatPrototype, prototype)
            {
                return Ok(Some(realm));
            }
            prototype = self.object_get_prototype_of(p, prototype)?;
        }
        Ok(None)
    }

    pub(super) fn date_time_format_getter(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        if self.date_time_locale(this).is_none() {
            return Err(self.type_error(p, "incompatible DateTimeFormat receiver".into()));
        }
        if let Some(bound) = self.date_time_slot(this, HiddenSlot::DateTimeFormatBound) {
            return Ok(bound);
        }
        let function = self.native_in(Native::IntlDateTimeFormatFormat, Value::NULL, Some(self.realm.globals));
        let bound = self.bind_function(p, function, &[this])?;
        self.override_builtin_function_name(bound, quench_runtime::static_atom!(""))?;
        self.set_hidden_value(this, HiddenSlot::DateTimeFormatBound, bound)?;
        Ok(bound)
    }

    pub(super) fn date_time_format(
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
            let symbol = vm.realm.intrinsics.intl_required(
                realm,
                IntlIntrinsic::DateTimeFormatFallbackSymbol,
                "Intl.DateTimeFormat fallback symbol",
            )?;
            vm.set_symbol_property(receiver, symbol, fallback)?;
            vm.set_property_attributes(
                receiver,
                PropertyKey::symbol(symbol),
                PropertyAttributes::FROZEN,
            );
            Ok(receiver)
        })
    }

    fn copy_formatter_slots(&mut self, receiver: Value, formatter: Value) -> Result<(), JsError> {
        for slot in [
            HiddenSlot::DateTimeFormatOptions,
            HiddenSlot::DateTimeFormatDate,
            HiddenSlot::DateTimeFormatTime,
            HiddenSlot::DateTimeFormatResolved,
        ] {
            if let Some(value) = self.date_time_slot(formatter, slot) {
                self.set_hidden_value(receiver, slot, value)?;
            }
        }
        Ok(())
    }

    fn date_time_parts_array(&mut self, parts: Vec<(String, String)>) -> Result<Value, JsError> {
        self.format_parts_array(parts.into_iter().map(|(kind, value)| (kind, value, None)))
    }

    fn date_time_parts_array_with_sources(
        &mut self,
        parts: Vec<(String, String, Option<String>)>,
    ) -> Result<Value, JsError> {
        self.format_parts_array(parts.into_iter().map(|(kind, value, source)| {
            (kind, value, source.map(|source| ("source", source)))
        }))
    }
}
