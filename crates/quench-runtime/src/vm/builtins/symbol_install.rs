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
        self.install_to_primitive(symbol_prototype, Native::SymbolToPrimitive, None)?;
        self.install_builtin_to_string_tag(symbol_prototype, "Symbol")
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
        self.global(program, crate::vm::native_rows::Holder::SymbolConstructor.global_name(), symbol)?;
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
