//! error objects: realm bindings.

use super::*;
mod function_prototype;

/// The globals a realm shares with the realm it is created from: the intrinsic constructors,
/// functions and values that are the same in every realm.
const SHARED_BINDINGS: &[Atom] = &[
    crate::vm::static_atoms::static_atom!("AggregateError"),
    crate::vm::static_atoms::static_atom!("Array"),
    crate::vm::static_atoms::static_atom!("ArrayBuffer"),
    crate::vm::static_atoms::static_atom!("BigInt"),
    crate::vm::static_atoms::static_atom!("BigInt64Array"),
    crate::vm::static_atoms::static_atom!("BigUint64Array"),
    crate::vm::static_atoms::static_atom!("Boolean"),
    crate::vm::static_atoms::static_atom!("DataView"),
    crate::vm::static_atoms::static_atom!("Date"),
    crate::vm::static_atoms::static_atom!("EvalError"),
    crate::vm::static_atoms::static_atom!("Float16Array"),
    crate::vm::static_atoms::static_atom!("Float32Array"),
    crate::vm::static_atoms::static_atom!("Float64Array"),
    crate::vm::static_atoms::static_atom!("Int8Array"),
    crate::vm::static_atoms::static_atom!("Int16Array"),
    crate::vm::static_atoms::static_atom!("Int32Array"),
    crate::vm::static_atoms::static_atom!("SharedArrayBuffer"),
    crate::vm::static_atoms::static_atom!("Uint8Array"),
    crate::vm::static_atoms::static_atom!("Uint8ClampedArray"),
    crate::vm::static_atoms::static_atom!("Uint16Array"),
    crate::vm::static_atoms::static_atom!("Uint32Array"),
    crate::vm::static_atoms::static_atom!("WeakMap"),
    crate::vm::static_atoms::static_atom!("WeakRef"),
    crate::vm::static_atoms::static_atom!("WeakSet"),
    crate::vm::static_atoms::static_atom!("decodeURI"),
    crate::vm::static_atoms::static_atom!("decodeURIComponent"),
    crate::vm::static_atoms::static_atom!("encodeURI"),
    crate::vm::static_atoms::static_atom!("encodeURIComponent"),
    crate::vm::static_atoms::static_atom!("escape"),
    crate::vm::static_atoms::static_atom!("isFinite"),
    crate::vm::static_atoms::static_atom!("isNaN"),
    crate::vm::static_atoms::static_atom!("unescape"),
];

impl Vm {
    pub(in crate::vm) fn install_host_globals(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.global(program, crate::vm::static_atoms::static_atom!("globalThis"), self.realm.globals)?;
        self.install_function_global(program)?;
        self.install_symbol_and_primitive_prototypes(program)?;
        self.install_boolean(program)?;
        self.install_host_capability_globals(program)
    }

    /// Installs the `Function` global, its prototype's `length`, `name` and `constructor` and
    /// the global's `Function` binding.
    fn install_function_global(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        let function = self.native_value(Native::Function);
        self.realm
            .intrinsics
            .function_constructors
            .insert((self.realm.globals, Native::Function), function);
        self.link_frozen_constructor(function, self.proto.function)?;
        self.set_builtin_value_named(
            self.proto.function,
            crate::vm::static_atoms::static_atom!("length"),
            Value::number(FUNCTION_PROTOTYPE_LENGTH),
        )?;
        let prototype_length = self.atom.length;
        self.set_property_attributes(
            self.proto.function,
            PropertyKey::string(prototype_length),
            PropertyAttributes::READ_ONLY,
        );
        self.set_builtin_function_name(self.proto.function, crate::vm::static_atoms::static_atom!(""))?;
        let length = self.atom.length;
        self.set_builtin_value_named(function, crate::vm::static_atoms::static_atom!("length"), Value::number(1.0))?;
        self.set_property_attributes(
            function,
            PropertyKey::string(length),
            PropertyAttributes::READ_ONLY,
        );
        self.set_builtin_function_name(function, crate::vm::static_atoms::static_atom!("Function"))?;
        self.global(program, crate::vm::static_atoms::static_atom!("Function"), function)
    }

    /// Installs `Symbol`, the `String` and `Number` prototypes' `valueOf` methods.
    fn install_symbol_and_primitive_prototypes(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let symbol = self.native_value(Native::Symbol);
        let symbol_prototype = self.object();
        self.set_named_constant(program, symbol, crate::vm::static_atoms::static_atom!("prototype"), symbol_prototype)?;
        self.set_builtin_value_named(symbol_prototype, crate::vm::static_atoms::static_atom!("constructor"), symbol)?;
        self.install_native_rows(
            program,
            symbol_prototype,
            super::super::native_rows::Holder::SymbolPrototype,
        )?;
        let description = self.native_value(Native::SymbolDescriptionGetter);
        self.install_symbol_description(symbol_prototype, description)?;
        for native in [Native::String, Native::Number] {
            let constructor = self.native_value(native);
            let prototype = self.object();
            self.set_builtin_value_named(constructor, crate::vm::static_atoms::static_atom!("prototype"), prototype)?;
            self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
            let value_of = match native {
                Native::String => Native::StringValueOf,
                Native::Number => Native::NumberValueOf,
                _ => unreachable!(),
            };
            let native_function = self.native_value(value_of);
            self.set_named(program, prototype, crate::vm::static_atoms::static_atom!("valueOf"), native_function)?;
        }
        Ok(())
    }

    /// Installs the globals the host's capabilities provide: `$262`'s realm and agent, the
    /// `IsHTMLDDA` marker and the plain native functions.
    fn install_host_capability_globals(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        for global in self.host.globals() {
            let native = match global.capability {
                CapabilityId::Done => Native::HostDone,
                CapabilityId::CreateRealm => {
                    let realm = self.install_realm_host_api(program, self.realm.globals)?;
                    self.install_host_agent(program, realm)?;
                    let name = self.intern_atom(global.name);
                    self.global(program, name, realm)?;
                    continue;
                }
                CapabilityId::IsHTMLDDA => {
                    let realm_atom = self.intern_atom(global.name);
                    let realm = self
                        .own_property(self.realm.globals, realm_atom)
                        .ok_or_else(|| JsError("IsHTMLDDA capability requires its host global".into()))?;
                    let native_is_h_t_m_l_d_d_a = self.native_value(Native::IsHTMLDDA);
                    self.set_named(program, realm, crate::vm::static_atoms::static_atom!("IsHTMLDDA"), native_is_h_t_m_l_d_d_a)?;
                    continue;
                }
                CapabilityId::WriteLine | CapabilityId::WriteErr | CapabilityId::ClockMillis => {
                    continue;
                }
            };
            let native_function = self.native_value(native);
            let name = self.intern_atom(global.name);
            self.global(program, name, native_function)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn install_abstract_module_source(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let constructor = self.native_value(Native::AbstractModuleSource);
        let prototype = self.object();
        self.set_named(program, constructor, crate::vm::static_atoms::static_atom!("prototype"), prototype)?;
        self.set_named(program, prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        let name = self.heap.alloc_string("AbstractModuleSource".into());
        self.set_named(program, constructor, crate::vm::static_atoms::static_atom!("name"), name)?;
        let name_atom = crate::vm::static_atoms::static_atom!("name");
        let prototype_atom = self.prototype_atom();
        let constructor_atom = self.atom.runtime.constructor;
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes::FROZEN,
        );
        self.set_property_attributes(
            prototype,
            PropertyKey::string(constructor_atom),
            PropertyAttributes::BUILTIN,
        );
        self.set_property_attributes(
            constructor,
            PropertyKey::string(name_atom),
            PropertyAttributes::READ_ONLY,
        );
        self.install_abstract_module_source_tag(prototype)
    }

    /// The `Symbol.toStringTag` accessor of the `AbstractModuleSource` prototype, which reads as
    /// `undefined` in the realm that has no tag of its own.
    fn install_abstract_module_source_tag(&mut self, prototype: Value) -> Result<(), JsError> {
        let to_string_tag = self
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
            .expect("well-known toStringTag symbol installed before module source intrinsics");
        self.set_symbol_property(prototype, to_string_tag, Value::UNDEFINED)?;
        let native_abstract_module_source_to_string_tag =
            self.native_value(Native::AbstractModuleSourceToStringTag);
        self.set_property_attributes(
            prototype,
            PropertyKey::symbol(to_string_tag),
            PropertyAttributes::builtin_accessor(Some(native_abstract_module_source_to_string_tag), None),
        );
        Ok(())
    }

    pub(super) fn bigint_constructor(
        &mut self,
        program: &ResidualProgram,
        value: Option<Value>,
    ) -> Result<Value, JsError> {
        let primitive = match value {
            Some(value) => self.to_primitive(program, value, "number")?,
            None => Value::UNDEFINED,
        };
        if matches!(self.heap.get(primitive), Some(Cell::BigInt(_))) {
            return Ok(primitive);
        }
        if let Some(number) = primitive.as_number() {
            return self.bigint_from_number(program, primitive, number);
        }
        if let Some(value) = primitive.as_bool() {
            return Ok(self.heap.alloc(Cell::bigint(u8::from(value).into())));
        }
        if let Some(text) = self.heap.string(primitive) {
            let parsed = crate::bigint::parse_string(text.host_string());
            return match parsed {
                Some(value) => Ok(self.heap.alloc(Cell::bigint(value))),
                None => {
                    let message = self.bigint_conversion_message(primitive);
                    self.syntax_error_result(program, &message)
                }
            };
        }
        Err(self.type_error(program, self.bigint_conversion_message(primitive)))
    }

    /// `BigInt(number)`: the BigInt of an integral `number` (`primitive`), and a RangeError for any
    /// other number.
    fn bigint_from_number(
        &mut self,
        program: &ResidualProgram,
        primitive: Value,
        number: f64,
    ) -> Result<Value, JsError> {
        // A safe integer is one digit (`-0` is `0n`), made in place with no `num_bigint` value.
        if let Some(integer) = self.bigint_of_safe_integer(primitive) {
            return Ok(integer);
        }
        let Some(integer) = crate::bigint::number_as_bigint(number) else {
            let detail = self.detail_string(primitive);
            return Err(self.range_error(
                program,
                format!(
                    "The number {detail} cannot be converted to a BigInt because it is not an integer"
                ),
            ));
        };
        Ok(self.heap.alloc(Cell::bigint(integer)))
    }

    pub(in crate::vm) fn create_realm(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<Value, JsError> {
        let global = self.create_realm_global(program)?;
        let realm = self.install_realm_host_api(program, global)?;
        for binding in self.host.globals() {
            if binding.capability == CapabilityId::CreateRealm {
                let name = self.intern_atom(binding.name);
                self.set_builtin_value_named(global, name, realm)?;
            }
        }
        Ok(realm)
    }

    pub(super) fn install_realm_host_api(
        &mut self,
        program: &ResidualProgram,
        global: Value,
    ) -> Result<Value, JsError> {
        let realm = self.object();
        self.set_named(program, realm, crate::vm::static_atoms::static_atom!("global"), global)?;
        let current_realm = global == self.realm.globals;
        for (name, native) in [
            (crate::vm::static_atoms::static_atom!("createRealm"), Native::CreateRealm),
            (crate::vm::static_atoms::static_atom!("evalScript"), Native::EvalScript),
            (crate::vm::static_atoms::static_atom!("detachArrayBuffer"), Native::DetachArrayBuffer),
            (crate::vm::static_atoms::static_atom!("gc"), Native::CollectGarbage),
            (crate::vm::static_atoms::static_atom!("AbstractModuleSource"), Native::AbstractModuleSource),
        ] {
            let method = self.native_in(native, Value::NULL, (!current_realm).then_some(global));
            // The primary module-source constructor installs its name with its prototype.
            if native != Native::AbstractModuleSource || !current_realm {
                self.set_builtin_function_name(method, name)?;
            }
            self.set_named(program, realm, name, method)?;
        }
        Ok(realm)
    }

    pub(super) fn install_realm_default_bindings(
        &mut self,
        program: &ResidualProgram,
        global: Value,
    ) -> Result<(), JsError> {
        let source_global = self.realm.globals;
        for &name in SHARED_BINDINGS {
            if self.own_property(global, name).is_some() {
                continue;
            }
            let Some(value) = self.own_property(source_global, name) else {
                continue;
            };
            let value = match self.heap.function(value).map(FunctionRecord::kind) {
                _ if name == crate::vm::static_atoms::static_atom!("Symbol") => value,
                Some(FunctionKind::Native(native)) => {
                    let function = self.named_native_in(native, Value::NULL, Some(global), name)?;
                    function
                }
                _ => value,
            };
            self.set_builtin_value_named(global, name, value)?;
        }
        for name in [
            crate::vm::static_atoms::static_atom!("Atomics"),
            crate::vm::static_atoms::static_atom!("Math"),
            crate::vm::static_atoms::static_atom!("Reflect"),
            crate::vm::static_atoms::static_atom!("WebAssembly"),
        ] {
            let atom = name;
            // A namespace still lazy in the source realm is built before the new realm shares it.
            self.materialize_lazy_data_property(program, source_global, PropertyKey::string(atom))?;
            if self.own_property(global, atom).is_none()
                && let Some(value) = self.own_property(source_global, atom)
            {
                self.set_builtin_value_named(global, name, value)?;
            }
        }
        Ok(())
    }
}
