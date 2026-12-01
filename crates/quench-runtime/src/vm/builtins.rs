use super::property_key::PropertyKey;
use super::wtf16::JsString;
use super::*;

mod atom_interning;
mod builtin_properties;
mod intrinsic_installers;
mod lazy_namespace;

/// Marks a cached atom field that has not been interned since the last program reset.
pub(super) const NO_CACHED_ATOM: Atom = Atom::MAX;
/// `Math`'s functions, in installation order: derived from the rows of `native_rows`.
const MATH_FUNCTIONS: &[(&str, Native)] = super::native_rows::MATH_FUNCTIONS;
/// The number of natives that are shared function objects: `Native::ALL` less the unshared ones.
const fn shared_native_count() -> usize {
    let mut count = 0;
    let mut index = 0;
    while index < Native::ALL.len() {
        if Native::ALL[index].has_shared_function() {
            count += 1;
        }
        index += 1;
    }
    count
}

/// The natives that are shared function objects, in discriminant order. Each row's native is
/// among them: `native_value` asserts that a native has a row or is listed here.
const NATIVES: [Native; shared_native_count()] = {
    let mut natives = [Native::Print; shared_native_count()];
    let mut count = 0;
    let mut index = 0;
    while index < Native::ALL.len() {
        if Native::ALL[index].has_shared_function() {
            natives[count] = Native::ALL[index];
            count += 1;
        }
        index += 1;
    }
    natives
};
/// The function objects every realm shares, one per `NATIVES` entry. Each is built on its
/// first read (`Vm::native_value`): a realm's installation reads fewer than half of them,
/// and a program reads the rest only through the builtins it uses.
pub(super) struct NativeTable {
    /// The realm that owns the table. Its function prototype is every entry's prototype,
    /// whichever realm is active when the entry is first read.
    realm: Value,
    /// Each entry's function, indexed by `Native` discriminant; `NULL` until first read.
    functions: Vec<Value>,
}

crate::snapshot::snap_struct!(NativeTable { realm, functions });

impl Default for NativeTable {
    fn default() -> Self {
        Self {
            realm: Value::NULL,
            functions: Vec::new(),
        }
    }
}

impl NativeTable {
    /// Empties the table for a realm whose entries are not yet built.
    fn reset(&mut self, realm: Value) {
        self.realm = realm;
        self.functions.clear();
    }

    #[inline(always)]
    pub(super) fn get(&self, kind: Native) -> Option<Value> {
        self.functions
            .get(kind as usize)
            .copied()
            .filter(|function| !function.is_null())
    }

    fn insert(&mut self, kind: Native, function: Value) {
        let index = kind as usize;
        if self.functions.len() <= index {
            self.functions.resize(index + 1, Value::NULL);
        }
        self.functions[index] = function;
    }

    /// The values the table keeps alive: its realm and the entries built so far.
    pub(super) fn roots(&self) -> impl Iterator<Item = Value> + '_ {
        std::iter::once(self.realm)
            .chain(self.functions.iter().copied())
            .filter(|value| !value.is_null())
    }
}

/// How much of a realm a VM installs when it initializes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RealmScope {
    /// Every builtin: the VM will run JavaScript.
    Complete,
    /// The prototypes, native functions and error intrinsics Wasm instances,
    /// their exports and their traps use. A VM first initialized for Wasm
    /// installs only these; executing JavaScript initializes a complete
    /// realm afresh (`Vm::execute`).
    Core,
}

#[cfg(test)]
mod namespace_tests {
    use super::*;
    use crate::{Engine, test_host::TestHost};

    #[test]
    fn a_new_realm_can_use_the_creators_unobserved_math_namespace() {
        for compile in [
            Engine::specialize as fn(&str, &str) -> _,
            Engine::specialize_unspecialized,
        ] {
            let program = compile("var other = $262.createRealm().global; print(typeof other.Math); print(typeof other.Math.sin); print(other.Math.abs(-4));", "lazy-realm-math.js").unwrap();
            for mode in [
                crate::ExecutionMode::Interpreted,
                crate::ExecutionMode::Compiled,
            ] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                vm.set_execution_mode(mode);
                vm.execute(&program).unwrap();
                assert_eq!(
                    &*vm.host_as::<TestHost>().lines(),
                    &["object", "function", "4"]
                );
            }
        }
    }

    #[test]
    fn independent_builtin_namespaces_remain_unallocated_until_observed() {
        let program = Engine::specialize("0", "namespace-preparation.js").unwrap();
        let mut vm = Vm::new(TestHost::default());
        vm.initialize(&program).unwrap();
        for name in [
            "Math",
            "Temporal",
            "Atomics",
            "Intl",
            "WebAssembly",
            "Reflect",
            "Proxy",
            "WeakRef",
            "FinalizationRegistry",
            "DataView",
        ] {
            let atom = vm.lookup_atom(name).unwrap();
            assert!(
                vm.is_pending_lazy_data_property(vm.realm.globals, PropertyKey::string(atom)),
                "{name}"
            );
        }
        assert!(vm.natives.get(Native::MathSin).is_none());
    }
}

impl Vm {
    pub(super) fn install_builtins(
        &mut self,
        program: &ResidualProgram,
        scope: RealmScope,
    ) -> Result<(), JsError> {
        self.install_prototypes();
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_prototypes");
        self.natives.reset(self.realm.globals);
        // A shared native proved before is no longer in the table (`RealmNativeProofs`).
        self.realm_native_proofs.forget();
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_native_function_table");
        // Error intrinsics must exist before any guarded initialization step.
        self.install_error_intrinsics(program)?;
        self.install_throw_type_error_for_realm(self.realm.globals)?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_core_errors");
        if scope == RealmScope::Core {
            return Ok(());
        }
        self.install_object_array_and_collections(program)?;
        self.install_iterators_and_immutable_globals(program)?;
        self.install_date_regexp_and_host(program)?;
        let symbol = self.install_symbol_constructor(program)?;
        self.install_symbol_prototype(program, symbol)?;
        self.install_function_prototype_has_instance()?;
        self.install_symbol_globals(program, symbol)?;
        let string = self.install_disposable_stacks_with_string(program)?;
        self.install_string_and_global_object(program, string)?;
        self.install_intl_uri_and_namespaces(program)?;
        self.install_webassembly_and_temporal(program)?;
        Ok(())
    }

    fn install_object_array_and_collections(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.install_object(program)?;
        self.install_console(program)?;
        self.install_array(program)?;
        if let Some(install) = self.builtins.typed_memory {
            install(self, program)?;
        }
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_object_arrays");
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_typed_memory");
        if let Some(install) = self.builtins.collections {
            install(self, program)?;
        }
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_collections");
        Ok(())
    }

    fn install_iterators_and_immutable_globals(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.install_iterators(program)?;
        let native_iterator_close = self.native_value(Native::IteratorClose);
        self.global(
            program,
            crate::bytecode::ITERATOR_CLOSE_BINDING,
            native_iterator_close,
        )?;
        for (name, value) in immutable_globals() {
            self.global(program, name, value)?;
            let atom = self.intern_atom(name);
            self.set_property_attributes(
                self.realm.globals,
                property_key::PropertyKey::string(atom),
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
        let native_print = self.native_value(Native::Print);
        self.global(program, "print", native_print)?;
        self.set_builtin_named(program, self.realm.globals, "eval", Native::Eval)?;
        let native_with_enter = self.native_value(Native::WithEnter);
        self.global(
            program,
            crate::bytecode::WITH_ENTER_BINDING,
            native_with_enter,
        )?;
        let native_with_exit = self.native_value(Native::WithExit);
        self.global(
            program,
            crate::bytecode::WITH_EXIT_BINDING,
            native_with_exit,
        )?;
        Ok(())
    }

    fn install_date_regexp_and_host(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
        if let Some(install) = self.builtins.date {
            install(self, program)?;
        }
        self.install_host_globals(program)?;
        self.install_errors(program)?;
        if let Some(install) = self.builtins.regexp {
            install(self, program)?;
        }
        if let Some(install) = self.builtins.shadow_realm {
            install(self, program)?;
        }
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_date_regexp_realms");
        Ok(())
    }

    fn install_symbol_constructor(&mut self, program: &ResidualProgram) -> Result<Value, JsError> {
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

    fn install_symbol_prototype(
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
        let to_string_tag = self.well_known_symbols[WellKnownSymbol::ToStringTag];
        let symbol_tag = self.heap.alloc_string(JsString::from_str("Symbol"));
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

    fn install_function_prototype_has_instance(&mut self) -> Result<(), JsError> {
        let has_instance_symbol = self.well_known_symbols[WellKnownSymbol::HasInstance];
        let has_instance = self.native_value(Native::FunctionPrototypeHasInstance);
        self.set_builtin_function_name(has_instance, "[Symbol.hasInstance]")?;
        self.set_symbol_property(self.function_proto, has_instance_symbol, has_instance)?;
        self.set_property_attributes(
            self.function_proto,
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

    fn install_symbol_globals(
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
        self.install_array_unscopables(self.array_proto)?;
        self.install_abstract_module_source(program)?;
        self.global(program, "Symbol", symbol)?;
        self.install_family_symbols(program)?;
        Ok(())
    }

    fn install_disposable_stacks_with_string(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<Value, JsError> {
        let native_disposable_stack = self.native_value(Native::DisposableStack);
        let native_async_disposable_stack = self.native_value(Native::AsyncDisposableStack);
        self.install_disposable_stacks(
            program,
            self.realm.globals,
            self.object_proto,
            native_disposable_stack,
            native_async_disposable_stack,
        )?;
        let string = self.native_value(Native::String);
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_symbols_disposal");
        Ok(string)
    }

    fn install_string_and_global_object(
        &mut self,
        program: &ResidualProgram,
        string: Value,
    ) -> Result<(), JsError> {
        self.install_string(program, string)?;
        self.install_native_rows(
            program,
            string,
            super::native_rows::Holder::StringConstructor,
        )?;
        self.global(program, "String", string)?;
        self.install_iterator_self(program)?;
        self.install_native_rows(
            program,
            self.realm.globals,
            super::native_rows::Holder::GlobalObject,
        )?;
        self.install_number(program)?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_core_builtins");
        Ok(())
    }

    fn install_intl_uri_and_namespaces(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        self.install_lazy_builtin_namespace(program, "Intl", Native::IntlInitialize)?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_intl");
        for (name, native) in [
            ("encodeURI", Native::EncodeUri),
            ("encodeURIComponent", Native::EncodeUriComponent),
            ("decodeURI", Native::DecodeUri),
            ("decodeURIComponent", Native::DecodeUriComponent),
        ] {
            self.set_builtin_named(program, self.realm.globals, name, native)?;
        }
        for (name, native) in [
            ("escape", Native::GlobalEscape),
            ("unescape", Native::GlobalUnescape),
        ] {
            self.set_builtin_named(program, self.realm.globals, name, native)?;
        }
        if let Some(install) = self.builtins.json {
            install(self, program)?;
        }
        self.install_lazy_builtin_namespace(program, "Reflect", Native::ReflectInitialize)?;
        self.install_lazy_builtin_namespace(program, "Math", Native::MathInitialize)?;
        if let Some(install) = self.builtins.promise {
            install(self, program)?;
        }
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_before_webassembly");
        Ok(())
    }

    fn install_webassembly_and_temporal(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        #[cfg(feature = "wasm")]
        self.install_lazy_builtin_namespace(program, "WebAssembly", Native::WebAssemblyInitialize)?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_builtins_before_temporal");
        self.install_lazy_builtin_namespace(program, "Temporal", Native::TemporalInitialize)?;
        #[cfg(feature = "profile-memory")]
        self.report_memory_if_enabled("runtime_temporal");
        Ok(())
    }

    pub fn empty_object(proto: Value) -> Object {
        Object::new(proto)
    }
    /// The shared function of a `NATIVES` entry, built in the table's realm on first read.
    pub fn native_value(&mut self, kind: Native) -> Value {
        if let Some(function) = self.natives.get(kind) {
            return function;
        }
        debug_assert!(
            super::native_rows::row_name(kind).is_some() || NATIVES.contains(&kind),
            "{kind:?} has no shared function"
        );
        let function = self.native_with_realm(kind, Value::NULL, self.natives.realm);
        self.natives.insert(kind, function);
        function
    }

    /// Whether `value` is the function every realm shares for `native` (`is_shared_native` of
    /// a function of that native): one comparison with the table's entry, no read of the
    /// function. The table enters only `native`'s own function under it (`native_value`).
    #[inline(always)]
    pub(super) fn is_shared_native_of(&self, value: Value, native: Native) -> bool {
        self.natives.get(native) == Some(value)
    }

    /// Whether `value` is the function every realm shares for its native: one native serves
    /// every realm, so it runs in the realm of its caller rather than switching to its own.
    pub(super) fn is_shared_native(&self, value: Value) -> bool {
        matches!(
            self.heap.function(value),
            Some(FunctionRecord { kind: FunctionKind::Native(kind), .. })
                if self.natives.get(*kind) == Some(value)
        )
    }
    pub(super) fn throw_type_error_for_current_realm(&mut self) -> Value {
        self.throw_type_error_for_realm(self.realm.globals)
    }
    pub(super) fn throw_type_error_for_realm(&mut self, global: Value) -> Value {
        match self
            .lookup_atom("\0quench:throw-type-error")
            .and_then(|atom| self.own_property(global, atom))
        {
            Some(thrower) => thrower,
            None => self.native_value(Native::ThrowTypeError),
        }
    }
    pub fn object(&mut self) -> Value {
        let prototype = self.realm_object_prototype(self.realm.globals);
        self.heap.alloc_empty_object(prototype)
    }

    pub(super) fn global(
        &mut self,
        _p: &ResidualProgram,
        name: &str,
        value: Value,
    ) -> Result<(), JsError> {
        let atom = self.intern_atom(name);
        self.set_property_with_attributes(
            self.realm.globals,
            atom,
            value,
            PropertyAttributes {
                writable: true,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod math_function_tests {
    use super::*;

    #[test]
    fn math_functions_are_the_math_natives() {
        for (name, native) in MATH_FUNCTIONS {
            assert!(native.is_math_function(), "Math.{name}");
        }
        for native in (0..Native::COUNT)
            .filter_map(Native::from_discriminant)
            .filter(|native| native.is_math_function())
        {
            assert!(
                MATH_FUNCTIONS.iter().any(|(_, listed)| *listed == native),
                "{native:?} is a Math function"
            );
        }
    }
}

/// The global object's value properties that are neither writable nor configurable (ECMA-262 19.1): no global
/// lexical declaration may shadow them (`HasRestrictedGlobalProperty`), so a read the global scope resolves is its constant.
pub fn immutable_globals() -> [(&'static str, Value); 3] {
    [
        ("undefined", Value::UNDEFINED),
        ("NaN", Value::number(f64::NAN)),
        ("Infinity", Value::number(f64::INFINITY)),
    ]
}
