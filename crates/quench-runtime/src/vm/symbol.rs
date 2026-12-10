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
        let prototype = self.heap.alloc_object(Self::empty_object(object_prototype));
        self.realm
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
        for (name, symbol) in self.well_known_symbols.clone().entries() {
            self.set_named_constant(program, constructor, name, symbol)?;
        }
        self.install_realm_native_rows(
            prototype,
            super::native_rows::Holder::SymbolPrototype,
            global,
        )?;
        self.install_to_primitive(prototype, Native::SymbolToPrimitive, Some(global))?;
        let description = self.native_with_realm(Native::SymbolDescriptionGetter, global, global);
        self.install_symbol_description(prototype, description)?;
        self.install_to_string_tag_if_present(prototype, "Symbol")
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
                let Some(description) = self.heap.symbol_data(value) else {
                    unreachable!("symbol value was checked above")
                };
                let text = format!("Symbol({})", description.as_deref().unwrap_or(""));
                Ok(self.heap.alloc_string(text.into()))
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
        if self.heap.is_symbol(this) {
            return Ok(this);
        }
        self.boxed_primitive_value(this)
            .filter(|value| self.heap.is_symbol(*value))
            .ok_or_else(|| self.type_error(p, message.into()))
    }

    /// `Symbol.prototype.description` of the validated `symbol`: its text, or undefined.
    fn symbol_description_value(&mut self, symbol: Value) -> Result<Value, JsError> {
        match self.heap.symbol_data(symbol) {
            Some(crate::heap::SymbolData {
                description: Some(description),
                ..
            }) => Ok(self.heap.alloc_string(JsString::from_text(description))),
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
                if let Some(value) = self.atom.symbol_registry.get(&key).copied() {
                    return Ok(value);
                }
                let value = self
                    .heap
                    .alloc_symbol(crate::heap::SymbolData::public(Some(key.clone())));
                self.atom.symbol_registry.insert(key, value);
                Ok(value)
            }
            Native::SymbolKeyFor => {
                let value = args.first().copied().unwrap_or(Value::UNDEFINED);
                if !self.heap.is_symbol(value) {
                    return Err(self.type_error(p, "symbol keyFor argument is not a symbol".into()));
                }
                Ok(self
                    .atom
                    .symbol_registry
                    .iter()
                    .find_map(|(key, candidate)| {
                        (*candidate == value).then(|| self.heap.alloc_string(key.clone().into()))
                    })
                    .unwrap_or(Value::UNDEFINED))
            }
            _ => Err(JsError("invalid symbol native".into())),
        }
    }
}
