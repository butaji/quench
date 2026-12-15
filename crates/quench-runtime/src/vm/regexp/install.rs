//! RegExp builtins: install.

use super::*;

impl Vm {
    /// The RegExp record of the realm `realm`, when its intrinsics are installed.
    pub(in crate::vm) fn regexp_record_in(&self, realm: Value) -> Option<&RegExpIntrinsics> {
        self.realm.intrinsics.regexp_intrinsics.get(&realm)
    }

    /// The RegExp record of the active realm, when its intrinsics are installed.
    pub(in crate::vm) fn regexp_record(&self) -> Option<&RegExpIntrinsics> {
        self.regexp_record_in(self.realm.globals)
    }

    pub(in crate::vm) fn regexp_record_mut(&mut self) -> Option<&mut RegExpIntrinsics> {
        self.realm
            .intrinsics
            .regexp_intrinsics
            .get_mut(&self.realm.globals)
    }

    /// The RegExp record of the active realm, whose intrinsics are installed with the realm.
    pub(in crate::vm) fn expect_regexp_record(&self) -> &RegExpIntrinsics {
        self.regexp_record()
            .expect("RegExp intrinsics are installed for the active realm")
    }

    pub(in crate::vm) fn expect_regexp_record_mut(&mut self) -> &mut RegExpIntrinsics {
        self.regexp_record_mut()
            .expect("RegExp intrinsics are installed for the active realm")
    }

    pub(in crate::vm) fn regexp_intrinsic_constructor(&self) -> Value {
        self.expect_regexp_record().constructor
    }

    pub(in crate::vm) fn install_regexp_intrinsics(
        &mut self,
        realm: Value,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        self.realm
            .intrinsics
            .regexp_intrinsics
            .insert(realm, RegExpIntrinsics::new(constructor, prototype));
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((realm, Native::RegExp), prototype);
        self.set_builtin_function_name(constructor, "RegExp")?;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes::FROZEN,
        );
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.install_regexp_methods(realm, constructor, prototype)
    }

    /// The `compile`, `exec`, `test` and `toString` methods of `prototype`: this realm's
    /// own natives for the intrinsic constructor, realm-bound ones for another constructor.
    fn install_regexp_methods(
        &mut self,
        realm: Value,
        constructor: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        let initial_constructor = self.native_value(Native::RegExp);
        for (name, native) in [
            ("compile", Native::RegExpCompile),
            ("exec", Native::RegExpExec),
            ("test", Native::RegExpTest),
            ("toString", Native::RegExpToString),
        ] {
            let method = if constructor == initial_constructor {
                self.native_value(native)
            } else {
                self.native_with_realm(native, realm, realm)
            };
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn install_regexp(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        for name in ["source", "flags", "lastIndex", "index", "input"] {
            self.intern_atom(name);
        }
        let constructor = self.native_value(Native::RegExp);
        self.proto.regexp = self.object();
        self.install_regexp_intrinsics(self.realm.globals, constructor, self.proto.regexp)?;
        self.set_builtin_named(program, constructor, "escape", Native::RegExpEscape)?;
        self.install_regexp_symbol_properties(constructor, self.proto.regexp, self.realm.globals)?;
        self.install_regexp_accessors(program, self.proto.regexp, self.realm.globals)?;
        self.install_regexp_legacy_accessors(program, constructor, self.realm.globals)?;
        self.global(program, "RegExp", constructor)
    }

    pub(in crate::vm) fn install_regexp_accessors(
        &mut self,
        program: &ResidualProgram,
        prototype: Value,
        realm: Value,
    ) -> Result<(), JsError> {
        // Preserve the existing prototype property order: hasIndices was
        // installed after the older accessors. Flags lookup uses canonical order.
        let (has_indices, older_flags) = REGEXP_FLAG_ACCESSORS
            .split_first()
            .expect("RegExp flag metadata includes hasIndices");
        for (name, native, _) in older_flags.iter().chain(std::iter::once(has_indices)) {
            self.install_flag_accessor(program, prototype, name, *native, realm)?;
        }
        for (name, native) in [
            ("source", Native::RegExpSource),
            ("flags", Native::RegExpFlags),
        ] {
            self.install_flag_accessor(program, prototype, name, native, realm)?;
        }
        Ok(())
    }

    /// Installs the configurable getter `native`, named `get name`, as the accessor property
    /// `name` of `prototype`.
    fn install_flag_accessor(
        &mut self,
        program: &ResidualProgram,
        prototype: Value,
        name: &str,
        native: Native,
        realm: Value,
    ) -> Result<(), JsError> {
        let getter = self.native_with_realm(native, realm, realm);
        self.set_builtin_function_name(getter, &format!("get {name}"))?;
        let atom = self.intern_atom(name);
        self.set_named(program, prototype, name, getter)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::string(atom),
            PropertyAttributes::builtin_accessor(Some(getter), None),
        );
        Ok(())
    }

    pub(in crate::vm) fn install_regexp_symbol_properties(
        &mut self,
        constructor: Value,
        prototype: Value,
        realm: Value,
    ) -> Result<(), JsError> {
        for (symbol, native, name) in regexp_symbol_methods() {
            if let Some(symbol) = self.well_known_symbols.get(symbol) {
                self.install_symbol_method(prototype, symbol, native, name, realm)?;
            }
        }
        self.install_species(constructor, |vm| {
            vm.native_with_realm(Native::RegExpSpecies, realm, realm)
        })
    }

    /// Installs the realm-bound method `native`, named `name`, under `symbol` on `prototype`:
    /// writable, not enumerable, configurable.
    fn install_symbol_method(
        &mut self,
        prototype: Value,
        symbol: Value,
        native: Native,
        name: &str,
        realm: Value,
    ) -> Result<(), JsError> {
        let method = self.native_with_realm(native, realm, realm);
        self.set_builtin_function_name(method, name)?;
        self.set_symbol_property(prototype, symbol, method)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::symbol(symbol),
            PropertyAttributes::BUILTIN,
        );
        Ok(())
    }

    pub(super) fn regexp_prototype_native_property(
        &self,
        prototype: Value,
        atom: Atom,
        expected: Native,
        accessor: bool,
    ) -> bool {
        let Some(attributes) = self.property_attributes(prototype, PropertyKey::string(atom))
        else {
            return false;
        };
        if attributes.accessor != accessor {
            return false;
        }
        let value = if accessor {
            let Some(getter) = attributes.getter else {
                return false;
            };
            getter
        } else {
            let Some(value) = self.own_property(prototype, atom) else {
                return false;
            };
            value
        };
        self.is_native_function(value, expected)
    }
}

/// The well-known symbols whose RegExp methods the prototype installs, with each method and its name.
fn regexp_symbol_methods() -> [(WellKnownSymbol, Native, &'static str); 5] {
    [
        (
            WellKnownSymbol::Match,
            Native::RegExpSymbolMatch,
            "[Symbol.match]",
        ),
        (
            WellKnownSymbol::Replace,
            Native::RegExpSymbolReplace,
            "[Symbol.replace]",
        ),
        (
            WellKnownSymbol::Search,
            Native::RegExpSymbolSearch,
            "[Symbol.search]",
        ),
        (
            WellKnownSymbol::Split,
            Native::RegExpSymbolSplit,
            "[Symbol.split]",
        ),
        (
            WellKnownSymbol::MatchAll,
            Native::RegExpSymbolMatchAll,
            "[Symbol.matchAll]",
        ),
    ]
}
