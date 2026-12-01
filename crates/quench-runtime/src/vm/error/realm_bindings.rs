//! error objects: realm bindings.

use super::realm_global::hidden_attributes;
use super::*;

/// The globals a realm shares with the realm it is created from: the intrinsic constructors,
/// functions and values that are the same in every realm.
const SHARED_BINDINGS: &[&str] = &[
    "AggregateError",
    "Array",
    "ArrayBuffer",
    "BigInt",
    "BigInt64Array",
    "BigUint64Array",
    "Boolean",
    "DataView",
    "Date",
    "EvalError",
    "Float16Array",
    "Float32Array",
    "Float64Array",
    "Int8Array",
    "Int16Array",
    "Int32Array",
    "SharedArrayBuffer",
    "Uint8Array",
    "Uint8ClampedArray",
    "Uint16Array",
    "Uint32Array",
    "WeakMap",
    "WeakRef",
    "WeakSet",
    "decodeURI",
    "decodeURIComponent",
    "encodeURI",
    "encodeURIComponent",
    "escape",
    "isFinite",
    "isNaN",
    "unescape",
];

impl Vm {
    pub(in crate::vm) fn install_host_globals(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.global(program, "globalThis", self.realm.globals)?;
        self.install_function_global(program)?;
        self.install_symbol_and_primitive_prototypes(program)?;
        self.install_boolean(program)?;
        if self
            .builtins
            .families
            .contains(super::super::BuiltinFamilies::BIGINT)
        {
            self.install_bigint(program)?;
        }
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
        self.set_builtin_value_named(function, "prototype", self.function_proto)?;
        let prototype = self.prototype_atom();
        self.set_property_attributes(
            function,
            PropertyKey::string(prototype),
            hidden_attributes(false),
        );
        self.set_builtin_value_named(self.function_proto, "constructor", function)?;
        self.set_builtin_value_named(
            self.function_proto,
            "length",
            Value::number(FUNCTION_PROTOTYPE_LENGTH),
        )?;
        let prototype_length = self.length_atom;
        self.set_property_attributes(
            self.function_proto,
            PropertyKey::string(prototype_length),
            hidden_attributes(true),
        );
        self.set_builtin_function_name(self.function_proto, "")?;
        let length = self.length_atom;
        self.set_builtin_value_named(function, "length", Value::number(1.0))?;
        self.set_property_attributes(
            function,
            PropertyKey::string(length),
            hidden_attributes(true),
        );
        self.set_builtin_function_name(function, "Function")?;
        self.global(program, "Function", function)
    }

    /// Installs `Symbol`, the `String` and `Number` prototypes' `valueOf` methods.
    fn install_symbol_and_primitive_prototypes(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let symbol = self.native_value(Native::Symbol);
        let symbol_prototype = self.object();
        self.set_named_constant(program, symbol, "prototype", symbol_prototype)?;
        self.set_builtin_value_named(symbol_prototype, "constructor", symbol)?;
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
            self.set_builtin_value_named(constructor, "prototype", prototype)?;
            self.set_builtin_value_named(prototype, "constructor", constructor)?;
            let value_of = match native {
                Native::String => Native::StringValueOf,
                Native::Number => Native::NumberValueOf,
                _ => unreachable!(),
            };
            let native_function = self.native_value(value_of);
            self.set_named(program, prototype, "valueOf", native_function)?;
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
                    self.install_test262_agent(program, realm)?;
                    self.global(program, global.name, realm)?;
                    continue;
                }
                CapabilityId::IsHTMLDDA => {
                    let realm_atom = self.intern_atom(global.name);
                    let realm = self
                        .own_property(self.realm.globals, realm_atom)
                        .ok_or_else(|| JsError("IsHTMLDDA capability requires $262".into()))?;
                    let native_is_h_t_m_l_d_d_a = self.native_value(Native::IsHTMLDDA);
                    self.set_named(program, realm, "IsHTMLDDA", native_is_h_t_m_l_d_d_a)?;
                    continue;
                }
                CapabilityId::WriteLine | CapabilityId::WriteErr | CapabilityId::ClockMillis => {
                    continue;
                }
            };
            let native_function = self.native_value(native);
            self.global(program, global.name, native_function)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn install_abstract_module_source(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let constructor = self.native_value(Native::AbstractModuleSource);
        let prototype = self.object();
        self.set_named(program, constructor, "prototype", prototype)?;
        self.set_named(program, prototype, "constructor", constructor)?;
        let name = self.heap.alloc_string("AbstractModuleSource".into());
        self.set_named(program, constructor, "name", name)?;
        let name_atom = self.intern_atom("name");
        let prototype_atom = self.prototype_atom();
        let constructor_atom = self.runtime_atoms.constructor;
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            hidden_attributes(false),
        );
        self.set_property_attributes(
            prototype,
            PropertyKey::string(constructor_atom),
            PropertyAttributes {
                writable: true,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_property_attributes(
            constructor,
            PropertyKey::string(name_atom),
            hidden_attributes(true),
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
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: true,
                getter: Some(native_abstract_module_source_to_string_tag),
                setter: None,
            },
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
                self.set_builtin_value_named(global, binding.name, realm)?;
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
        self.set_named(program, realm, "global", global)?;
        let current_realm = global == self.realm.globals;
        for (name, native) in [
            ("createRealm", Native::CreateRealm),
            ("evalScript", Native::EvalScript),
            ("detachArrayBuffer", Native::DetachArrayBuffer),
            ("gc", Native::CollectGarbage),
            ("AbstractModuleSource", Native::AbstractModuleSource),
        ] {
            let method = self.realm_native_value(native, global, current_realm);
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
        for name in SHARED_BINDINGS {
            let atom = self.intern_atom(name);
            if self.own_property(global, atom).is_some() {
                continue;
            }
            let Some(value) = self.own_property(source_global, atom) else {
                continue;
            };
            let value = match self.heap.function(value) {
                _ if *name == "Symbol" => value,
                Some(FunctionRecord {
                    kind: FunctionKind::Native(native),
                    ..
                }) => {
                    let function = self.native_with_realm(*native, Value::NULL, global);
                    self.set_builtin_function_name(function, name)?;
                    function
                }
                _ => value,
            };
            self.set_builtin_value_named(global, name, value)?;
        }
        for name in ["Atomics", "Math", "Reflect", "WebAssembly"] {
            let atom = self.intern_atom(name);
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

    pub(super) fn install_function_prototype_for_realm(
        &mut self,
        global: Value,
        object_prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        self.install_function_constructor_properties(constructor)?;
        let prototype = self.alloc_function_prototype(global, object_prototype, constructor)?;
        self.install_function_prototype_members(global, prototype, constructor)?;
        let name = self.intern_atom("Function");
        self.set_property_attributes(
            global,
            PropertyKey::string(name),
            PropertyAttributes {
                writable: true,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        Ok(())
    }

    /// The name and length of the `Function` constructor, the length hidden from enumeration.
    fn install_function_constructor_properties(
        &mut self,
        constructor: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_function_name(constructor, "Function")?;
        self.set_builtin_value_named(constructor, "length", Value::number(1.0))?;
        let constructor_length = self.length_atom;
        self.set_property_attributes(
            constructor,
            PropertyKey::string(constructor_length),
            hidden_attributes(true),
        );
        Ok(())
    }

    /// Allocates `%Function.prototype%`, registers it and `Function` as the realm's intrinsics,
    /// and links the constructor to it.
    fn alloc_function_prototype(
        &mut self,
        global: Value,
        object_prototype: Value,
        constructor: Value,
    ) -> Result<Value, JsError> {
        let prototype = self.alloc_function_in(
            FunctionRecord {
                object: Self::empty_object(object_prototype),
                kind: FunctionKind::Native(Native::FunctionPrototype),
                env: Value::NULL,
            },
            global,
        );
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Function), prototype);
        self.realm
            .intrinsics
            .function_constructors
            .insert((global, Native::Function), constructor);
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            hidden_attributes(false),
        );
        Ok(prototype)
    }

    /// The properties of `%Function.prototype%`: its `constructor`, `length`, `name`, methods,
    /// `[Symbol.hasInstance]` and the poisoned `caller` and `arguments`.
    fn install_function_prototype_members(
        &mut self,
        global: Value,
        prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.set_builtin_value_named(prototype, "length", Value::number(0.0))?;
        let length = self.length_atom;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(length),
            hidden_attributes(true),
        );
        self.set_builtin_function_name(prototype, "")?;
        for (name, native) in [
            ("call", Native::FunctionCall),
            ("apply", Native::FunctionApply),
            ("bind", Native::FunctionBind),
            ("toString", Native::FunctionToString),
        ] {
            let method = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        self.install_function_has_instance(global, prototype)?;
        self.install_poisoned_function_properties(global, prototype)
    }

    /// `%Function.prototype%[@@hasInstance]`, when the realm has the well-known symbol.
    fn install_function_has_instance(
        &mut self,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        if let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::HasInstance) {
            let method =
                self.native_with_realm(Native::FunctionPrototypeHasInstance, global, global);
            self.set_builtin_function_name(method, "[Symbol.hasInstance]")?;
            self.set_symbol_property(prototype, symbol, method)?;
            self.set_property_attributes(
                prototype,
                PropertyKey::symbol(symbol),
                hidden_attributes(false),
            );
        }
        Ok(())
    }

    /// The `caller` and `arguments` accessors of `%Function.prototype%`, which throw.
    fn install_poisoned_function_properties(
        &mut self,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        let throw_type_error = self.throw_type_error_for_realm(global);
        for key in ["caller", "arguments"] {
            let atom = self.intern_atom(key);
            self.set_property_with_attributes(
                prototype,
                atom,
                Value::UNDEFINED,
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: true,
                    getter: Some(throw_type_error),
                    setter: Some(throw_type_error),
                },
            )?;
        }
        Ok(())
    }
}
