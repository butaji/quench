//! Realm builtin installation: the `Symbol` constructor, its prototype and the symbol globals.

use super::*;

impl Vm {
    pub(super) fn install_symbol_constructor(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<Value, JsError> {
        let symbol = self.native_value(Native::Symbol);
        self.set_builtin_function_name(symbol, "Symbol")?;
        self.install_native_rows(
            program,
            symbol,
            super::native_rows::Holder::SymbolConstructor,
        )?;
        for well_known in WellKnownSymbol::ALL {
            let name = well_known.name();
            let value = self
                .heap
                .alloc_symbol(crate::heap::SymbolData::public(Some(format!(
                    "Symbol.{name}"
                ))));
            self.well_known_symbols.insert(well_known, value);
            self.set_named_constant(program, symbol, name, value)?;
        }
        Ok(symbol)
    }

    pub(super) fn install_symbol_prototype(
        &mut self,
        program: &ResidualProgram,
        symbol: Value,
    ) -> Result<(), JsError> {
        let symbol_prototype_atom = self.prototype_atom();
        let symbol_prototype = self.get_property(program, symbol, symbol_prototype_atom)?;
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((self.realm.globals, Native::Symbol), symbol_prototype);
        self.install_symbol_to_primitive(symbol_prototype)?;
        self.install_symbol_to_string_tag(symbol_prototype)
    }

    /// `Symbol.prototype[@@toPrimitive]`.
    fn install_symbol_to_primitive(&mut self, symbol_prototype: Value) -> Result<(), JsError> {
        let symbol_to_primitive = self.native_value(Native::SymbolToPrimitive);
        self.set_builtin_function_name(symbol_to_primitive, "[Symbol.toPrimitive]")?;
        let to_primitive = self.well_known_symbols[WellKnownSymbol::ToPrimitive];
        self.set_symbol_property(symbol_prototype, to_primitive, symbol_to_primitive)?;
        self.set_property_attributes(
            symbol_prototype,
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
        Ok(())
    }

    /// `Symbol.prototype[@@toStringTag]`, the text `"Symbol"`.
    fn install_symbol_to_string_tag(&mut self, symbol_prototype: Value) -> Result<(), JsError> {
        let to_string_tag = self.well_known_symbols[WellKnownSymbol::ToStringTag];
        let symbol_tag = self.heap.alloc_string(JsString::from_text("Symbol"));
        self.set_symbol_property(symbol_prototype, to_string_tag, symbol_tag)?;
        self.set_property_attributes(
            symbol_prototype,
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
        Ok(())
    }

    pub(super) fn install_function_prototype_has_instance(&mut self) -> Result<(), JsError> {
        let has_instance_symbol = self.well_known_symbols[WellKnownSymbol::HasInstance];
        let has_instance = self.native_value(Native::FunctionPrototypeHasInstance);
        self.set_builtin_function_name(has_instance, "[Symbol.hasInstance]")?;
        self.set_symbol_property(self.proto.function, has_instance_symbol, has_instance)?;
        self.set_property_attributes(
            self.proto.function,
            property_key::PropertyKey::symbol(has_instance_symbol),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        Ok(())
    }

    pub(super) fn install_symbol_globals(
        &mut self,
        program: &ResidualProgram,
        symbol: Value,
    ) -> Result<(), JsError> {
        if self.builtins.collections.is_some() {
            self.install_lazy_builtin_namespace(
                program,
                "FinalizationRegistry",
                Native::FinalizationRegistryInitialize,
            )?;
        }
        self.install_array_species()?;
        self.install_array_unscopables(self.proto.array)?;
        self.install_abstract_module_source(program)?;
        self.global(program, "Symbol", symbol)?;
        self.install_family_symbols(program)?;
        // After the well-known symbols: `BigInt.prototype[Symbol.toStringTag]`.
        if self
            .builtins
            .families
            .contains(crate::vm::BuiltinFamilies::BIGINT)
        {
            self.install_bigint(program)?;
        }
        Ok(())
    }
}
