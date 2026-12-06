use super::*;

impl Vm {
    pub(super) fn install_symbol_for_realm(
        &mut self,
        program: &ResidualProgram,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_with_realm(Native::Symbol, global, global);
        self.set_builtin_function_name(constructor, "Symbol")?;
        let prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((global, Native::Symbol), prototype);
        self.set_named_constant(program, constructor, "prototype", prototype)?;
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.set_builtin_value_named(global, "Symbol", constructor)?;
        self.install_realm_native_rows(
            constructor,
            super::native_rows::Holder::SymbolConstructor,
            global,
        )?;
        for (name, symbol) in self.atom_state.well_known_symbols.clone().entries() {
            self.set_named_constant(program, constructor, name, symbol)?;
        }
        self.install_realm_native_rows(
            prototype,
            super::native_rows::Holder::SymbolPrototype,
            global,
        )?;
        self.install_realm_symbol_to_primitive(prototype, global)?;
        let description = self.native_with_realm(Native::SymbolDescriptionGetter, global, global);
        self.install_symbol_description(prototype, description)?;
        self.install_realm_symbol_to_string_tag(prototype)
    }

    /// `Symbol.prototype[@@toPrimitive]` of a realm, when the well-known symbol exists.
    fn install_realm_symbol_to_primitive(
        &mut self,
        prototype: Value,
        global: Value,
    ) -> Result<(), JsError> {
        if let Some(to_primitive) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::ToPrimitive)
        {
            let method = self.native_with_realm(Native::SymbolToPrimitive, global, global);
            self.set_builtin_function_name(method, "[Symbol.toPrimitive]")?;
            self.set_symbol_property(prototype, to_primitive, method)?;
            self.set_property_attributes(
                prototype,
                PropertyKey::symbol(to_primitive),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        Ok(())
    }

    /// `Symbol.prototype[@@toStringTag]` of a realm, the text `"Symbol"`, when the symbol exists.
    fn install_realm_symbol_to_string_tag(&mut self, prototype: Value) -> Result<(), JsError> {
        if let Some(to_string_tag) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
        {
            let tag = self.core.heap.alloc_string(JsString::from_str("Symbol"));
            self.set_symbol_property(prototype, to_string_tag, tag)?;
            self.set_property_attributes(
                prototype,
                PropertyKey::symbol(to_string_tag),
                PropertyAttributes {
                    writable: false,
                    enumerable: false,
                    configurable: true,
                    accessor: false,
                    getter: None,
                    setter: None,
                },
            );
        }
        Ok(())
    }

    /// `Symbol.prototype.description`, an accessor whose getter is `getter`.
    pub(super) fn install_symbol_description(
        &mut self,
        prototype: Value,
        getter: Value,
    ) -> Result<(), JsError> {
        self.set_builtin_function_name(getter, "get description")?;
        let description_atom = self.intern_atom("description");
        self.set_property_with_attributes(
            prototype,
            description_atom,
            Value::UNDEFINED,
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: true,
                getter: Some(getter),
                setter: None,
            },
        )?;
        Ok(())
    }

    pub(super) fn call_symbol_constructor(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let description = match args.first().copied() {
            None | Some(Value::UNDEFINED) => None,
            Some(value) => Some(self.to_string(p, value)?),
        };
        Ok(self
            .heap
            .alloc_symbol(crate::heap::SymbolData::public(description)))
    }

    pub(super) fn call_symbol_value_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        match native {
            Native::SymbolToString => {
                let value =
                    self.symbol_receiver(p, this, "Symbol method receiver is not a symbol")?;
                let Some(description) = self.core.heap.symbol_data(value) else {
                    unreachable!("symbol value was checked above")
                };
                let text = format!("Symbol({})", description.as_deref().unwrap_or(""));
                Ok(self.core.heap.alloc_string(text.into()))
            }
            Native::SymbolValueOf | Native::SymbolToPrimitive => self.symbol_receiver(
                p,
                this,
                "Symbol.prototype.valueOf called on incompatible receiver",
            ),
            Native::SymbolDescriptionGetter => {
                let symbol = self.symbol_receiver(
                    p,
                    this,
                    "Symbol.prototype.description called on incompatible receiver",
                )?;
                self.symbol_description_value(symbol)
            }
            _ => Err(JsError("invalid Symbol method".into())),
        }
    }

    /// The symbol a Symbol method's receiver names: the receiver itself, or the symbol a boxed
    /// primitive holds; any other receiver is a TypeError with `message`.
    fn symbol_receiver(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        message: &str,
    ) -> Result<Value, JsError> {
        if self.core.heap.is_symbol(this) {
            return Ok(this);
        }
        self.boxed_primitive_value(this)
            .filter(|value| self.core.heap.is_symbol(*value))
            .ok_or_else(|| self.type_error(p, message.into()))
    }

    /// `Symbol.prototype.description` of the validated `symbol`: its text, or undefined.
    fn symbol_description_value(&mut self, symbol: Value) -> Result<Value, JsError> {
        match self.core.heap.symbol_data(symbol) {
            Some(crate::heap::SymbolData {
                description: Some(description),
                ..
            }) => Ok(self.core.heap.alloc_string(JsString::from_str(description))),
            Some(crate::heap::SymbolData {
                description: None, ..
            }) => Ok(Value::UNDEFINED),
            _ => unreachable!("symbol receiver was validated"),
        }
    }

    pub fn call_symbol_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::SymbolFor => {
                let key = self.to_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                if let Some(value) = self.atom_state.symbol_registry.get(&key).copied() {
                    return Ok(value);
                }
                let value = self
                    .heap
                    .alloc_symbol(crate::heap::SymbolData::public(Some(key.clone())));
                self.atom_state.symbol_registry.insert(key, value);
                Ok(value)
            }
            Native::SymbolKeyFor => {
                let value = args.first().copied().unwrap_or(Value::UNDEFINED);
                if !self.core.heap.is_symbol(value) {
                    return Err(self.type_error(p, "symbol keyFor argument is not a symbol".into()));
                }
                Ok(self
                    .symbol_registry
                    .iter()
                    .find_map(|(key, candidate)| {
                        (*candidate == value)
                            .then(|| self.core.heap.alloc_string(key.clone().into()))
                    })
                    .unwrap_or(Value::UNDEFINED))
            }
            _ => Err(JsError("invalid symbol native".into())),
        }
    }
}
