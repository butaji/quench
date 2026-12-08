//! error objects: realm bindings.

use super::realm_global::hidden_attributes;
use super::*;
#[path = "realm_bindings/function_prototype.rs"]
mod function_prototype;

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

/// Whether every realm holds a global binding `name` (`SHARED_BINDINGS`): a read of it never raises a
/// ReferenceError, whatever host made the realm.
pub fn is_shared_binding(name: &str) -> bool {
    SHARED_BINDINGS.contains(&name)
}

impl Vm {
    pub(in crate::vm) fn install_host_globals(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.global(program, "globalThis", self.realm.globals)?;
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
        self.set_builtin_value_named(function, "prototype", self.proto.function)?;
        let prototype = self.prototype_atom();
        self.set_property_attributes(
            function,
            PropertyKey::string(prototype),
            hidden_attributes(false),
        );
        self.set_builtin_value_named(self.proto.function, "constructor", function)?;
        self.set_builtin_value_named(
            self.proto.function,
            "length",
            Value::number(FUNCTION_PROTOTYPE_LENGTH),
        )?;
        let prototype_length = self.atom.length;
        self.set_property_attributes(
            self.proto.function,
            PropertyKey::string(prototype_length),
            hidden_attributes(true),
        );
        self.set_builtin_function_name(self.proto.function, "")?;
        let length = self.atom.length;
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
                    let undetectable = self.alloc_undetectable();
                    self.set_named(program, realm, "IsHTMLDDA", undetectable)?;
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

    /// The [[IsHTMLDDA]] object (Annex B.3.6): a callable proxy cell of kind `Undetectable` over the
    /// native that answers `null`, with a handler of no traps, so every internal method is the
    /// target's. It lives in a legacy slot, outside the direct function family, so a direct
    /// function's word proves it is no such object (`staged::value::may_be_undetectable`).
    fn alloc_undetectable(&mut self) -> Value {
        let target = self.native_value(Native::IsHTMLDDA);
        let handler = self
            .heap
            .alloc_object(crate::heap::Object::new(Value::NULL));
        self.heap.alloc(Cell::Proxy {
            object: Box::new(crate::heap::Object::proxy(self.proto.object)),
            kind: ProxyKind::Undetectable,
            target,
            handler,
        })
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
        let constructor_atom = self.atom.runtime.constructor;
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
}
