//! Realm builtin installation: intrinsic installers.

use super::*;

impl Vm {
    pub(super) fn install_prototypes(&mut self) {
        self.proto.object = self.heap.alloc_object(Self::empty_object(Value::NULL));
        self.proto.function = self.alloc_function_in(
            FunctionRecord {
                object: Self::empty_object(self.proto.object),
                kind: FunctionKind::Native(Native::FunctionPrototype),
                env: Value::NULL,
            },
            self.realm.globals,
        );
        for (native, prototype) in [
            (Native::Object, self.proto.object),
            (Native::Function, self.proto.function),
        ] {
            self.realm
                .intrinsics
                .builtin_prototypes
                .insert((self.realm.globals, native), prototype);
        }
        let object_proto = self.proto.object;
        self.object_data_mut(self.realm.globals)
            .unwrap()
            .set_proto(object_proto);
    }

    pub(super) fn install_console(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let console = self.object();
        let native_print = self.native_value(Native::Print);
        let native_error = self.native_value(Native::PrintError);
        for (name, value) in [
            ("log", native_print),
            ("info", native_print),
            ("warn", native_error),
            ("error", native_error),
        ] {
            self.set_named(program, console, name, value)?;
        }
        self.global(program, "console", console)
    }

    /// `Date.prototype[@@toPrimitive]`, the method every `Date`'s conversion starts at.
    pub(in crate::vm) fn install_date_to_primitive(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let date = self.native_value(Native::Date);
        let prototype_atom = self.prototype_atom();
        let prototype = self.get_property(program, date, prototype_atom)?;
        self.install_to_primitive(prototype, Native::DateToPrimitive, None)
    }

    /// `prototype[@@toPrimitive]`: the built-in `native`, of the realm of `global` when given.
    /// Nothing while the realm lacks the symbol.
    pub(in crate::vm) fn install_to_primitive(
        &mut self,
        prototype: Value,
        native: Native,
        global: Option<Value>,
    ) -> Result<(), JsError> {
        if self
            .well_known_symbols
            .get(WellKnownSymbol::ToPrimitive)
            .is_none()
        {
            return Ok(());
        }
        let method = match global {
            Some(global) => self.native_with_realm(native, global, global),
            None => self.native_value(native),
        };
        self.set_builtin_function_name(method, "[Symbol.toPrimitive]")?;
        self.define_builtin_symbol_value(prototype, WellKnownSymbol::ToPrimitive, method)?;
        Ok(())
    }

    /// `object[@@symbol] = value` as built-ins define their symbol-keyed values: read-only,
    /// not enumerable, configurable. `false`, defining nothing, while the realm lacks `symbol`.
    pub(in crate::vm) fn define_builtin_symbol_value(
        &mut self,
        object: Value,
        symbol: WellKnownSymbol,
        value: Value,
    ) -> Result<bool, JsError> {
        let Some(key) = self.well_known_symbols.get(symbol) else {
            return Ok(false);
        };
        self.set_symbol_property(object, key, value)?;
        self.set_property_attributes(
            object,
            PropertyKey::symbol(key),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        Ok(true)
    }

    /// `object[@@toStringTag] = tag`, where the realm has the symbol.
    pub(in crate::vm) fn install_to_string_tag_if_present(
        &mut self,
        object: Value,
        tag: &str,
    ) -> Result<(), JsError> {
        if self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .is_some()
        {
            let value = self.heap.alloc_string(JsString::from_text(tag));
            self.define_builtin_symbol_value(object, WellKnownSymbol::ToStringTag, value)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn install_json_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
    ) -> Result<(), JsError> {
        let prototype = self.realm_object_prototype(global);
        let json = self.heap.alloc_object(Self::empty_object(prototype));
        self.install_builtin_to_string_tag(json, "JSON")?;
        let realm = (global != self.realm.globals).then_some(global);
        self.install_rows_in_realm(
            program,
            json,
            super::super::native_rows::Holder::Json,
            realm,
        )?;
        self.set_builtin_value_named(global, "JSON", json)
    }

    pub(in crate::vm) fn install_reflect(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let reflect = self.object();
        self.install_native_rows(program, reflect, super::super::native_rows::Holder::Reflect)?;
        self.install_builtin_to_string_tag(reflect, "Reflect")?;
        self.seal_initialized_intrinsic(reflect);
        self.global(program, "Reflect", reflect)
    }

    pub(in crate::vm) fn install_math(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let math = self.object();
        self.install_builtin_to_string_tag(math, "Math")?;
        // Functions, then value properties: the order Node's `Math` lists them in.
        for (name, native) in MATH_FUNCTIONS {
            self.set_builtin_named(program, math, name, *native)?;
        }
        for (name, value) in [
            ("E", std::f64::consts::E),
            ("LN10", std::f64::consts::LN_10),
            ("LN2", std::f64::consts::LN_2),
            ("LOG10E", std::f64::consts::LOG10_E),
            ("LOG2E", std::f64::consts::LOG2_E),
            ("PI", std::f64::consts::PI),
            ("SQRT1_2", std::f64::consts::FRAC_1_SQRT_2),
            ("SQRT2", std::f64::consts::SQRT_2),
        ] {
            self.set_named_constant(program, math, name, Value::number(value))?;
        }
        self.seal_initialized_intrinsic(math);
        self.global(program, "Math", math)
    }

    /// Installs `constructor[@@species]`, the accessor every species-reading constructor
    /// carries (configurable, not enumerable, no setter), whose getter `getter` makes; nothing
    /// where the realm has no @@species.
    pub(in crate::vm) fn install_species(
        &mut self,
        constructor: Value,
        getter: impl FnOnce(&mut Self) -> Value,
    ) -> Result<(), JsError> {
        let Some(species) = self.well_known_symbols.get(WellKnownSymbol::Species) else {
            return Ok(());
        };
        let getter = getter(self);
        self.set_builtin_function_name(getter, "get [Symbol.species]")?;
        self.set_symbol_property(constructor, species, Value::UNDEFINED)?;
        let attributes = PropertyAttributes {
            writable: false,
            enumerable: false,
            configurable: true,
            accessor: true,
            getter: Some(getter),
            setter: None,
        };
        self.set_property_attributes(constructor, PropertyKey::symbol(species), attributes);
        Ok(())
    }

    pub fn install_builtin_to_string_tag(
        &mut self,
        object: Value,
        tag: &str,
    ) -> Result<(), JsError> {
        if self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .is_none()
        {
            return Err(JsError("Symbol.toStringTag is not initialized".into()));
        }
        let value = self.heap.alloc_string(tag.into());
        self.define_builtin_symbol_value(object, WellKnownSymbol::ToStringTag, value)?;
        Ok(())
    }

    pub(in crate::vm) fn install_throw_type_error_for_realm(
        &mut self,
        global: Value,
    ) -> Result<Value, JsError> {
        const INTRINSIC_KEY: &str = "\0quench:throw-type-error";
        let thrower = self.native_with_realm(Native::ThrowTypeError, global, global);
        self.set_builtin_function_name(thrower, "")?;
        for name in ["length", "name"] {
            let atom = self.intern_atom(name);
            self.set_property_attributes(
                thrower,
                PropertyKey::string(atom),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: false,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        self.object_data_mut(thrower)
            .expect("ThrowTypeError is a function object")
            .set_extensible(false);
        self.set_builtin_value_named(global, INTRINSIC_KEY, thrower)?;
        Ok(thrower)
    }

    /// Installs `holder`'s rows on `target` as the shared builtin functions, in row order.
    pub(in crate::vm) fn install_native_rows(
        &mut self,
        program: &ResidualProgram,
        target: Value,
        holder: super::super::native_rows::Holder,
    ) -> Result<(), JsError> {
        for row in super::super::native_rows::NATIVE_ROWS
            .iter()
            .filter(|row| row.holder == holder)
        {
            self.set_builtin_named(program, target, row.name, row.native)?;
        }
        Ok(())
    }

    /// Installs `holder`'s rows on `target` as functions of `global`'s realm, in row order.
    pub(in crate::vm) fn install_realm_native_rows(
        &mut self,
        target: Value,
        holder: super::super::native_rows::Holder,
        global: Value,
    ) -> Result<(), JsError> {
        for row in super::super::native_rows::NATIVE_ROWS
            .iter()
            .filter(|row| row.holder == holder)
        {
            let function = self.native_with_realm(row.native, Value::NULL, global);
            self.set_builtin_function_name(function, row.name)?;
            self.set_builtin_value_named(target, row.name, function)?;
        }
        Ok(())
    }

    /// Installs `holder`'s rows on `target`: as the shared builtin functions when `realm` is `None`,
    /// else as functions of `realm`.
    pub(in crate::vm) fn install_rows_in_realm(
        &mut self,
        program: &ResidualProgram,
        target: Value,
        holder: super::super::native_rows::Holder,
        realm: Option<Value>,
    ) -> Result<(), JsError> {
        match realm {
            None => self.install_native_rows(program, target, holder),
            Some(global) => self.install_realm_native_rows(target, holder, global),
        }
    }
}
