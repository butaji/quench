/// `ShadowRealm.prototype.importValue`'s length: its specifier and export name.
const IMPORT_VALUE_LENGTH: f64 = 2.0;
use super::*;

mod imports;
mod wrapped_functions;

impl Vm {
    pub(super) fn install_shadow_realm(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let constructor = self.native_value(Native::ShadowRealm);
        self.prototypes.shadow_realm_proto = self.install_shadow_realm_for_realm(
            program,
            self.core.realm.globals,
            constructor,
            self.prototypes.object_proto,
        )?;
        self.install_shadow_realm_tag(self.prototypes.shadow_realm_proto)?;
        self.global(program, "ShadowRealm", constructor)
    }

    pub(super) fn install_shadow_realm_for_realm(
        &mut self,
        _program: &ResidualProgram,
        global: Value,
        constructor: Value,
        object_prototype: Value,
    ) -> Result<Value, JsError> {
        let prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.install_shadow_realm_methods(prototype, global)?;
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        self.set_builtin_function_name(constructor, "ShadowRealm")?;
        self.set_builtin_function_length(constructor, 0.0)?;
        self.set_builtin_value_named(global, "ShadowRealm", constructor)?;
        self.set_shadow_realm_link_attributes(prototype, constructor);
        self.install_shadow_realm_tag(prototype)?;
        Ok(prototype)
    }

    /// The `evaluate` and `importValue` methods of a realm's ShadowRealm prototype.
    fn install_shadow_realm_methods(
        &mut self,
        prototype: Value,
        global: Value,
    ) -> Result<(), JsError> {
        for (name, native, length) in [
            ("evaluate", Native::ShadowRealmEvaluate, 1.0),
            (
                "importValue",
                Native::ShadowRealmImportValue,
                IMPORT_VALUE_LENGTH,
            ),
        ] {
            let method = self.native_with_realm(native, Value::NULL, global);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_function_length(method, length)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        Ok(())
    }

    /// The attributes of the link between ShadowRealm's `prototype` and its `constructor`.
    fn set_shadow_realm_link_attributes(&mut self, prototype: Value, constructor: Value) {
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            constructor,
            PropertyKey::string(prototype_atom),
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: false,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        let constructor_atom = self.atom_state.runtime_atoms.constructor;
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
    }

    pub(super) fn install_shadow_realm_tag(&mut self, prototype: Value) -> Result<(), JsError> {
        let Some(tag) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::ToStringTag)
        else {
            return Ok(());
        };
        let value = self.core.heap.alloc_string("ShadowRealm".into());
        self.set_symbol_property(prototype, tag, value)?;
        self.set_property_attributes(
            prototype,
            PropertyKey::symbol(tag),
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

    pub(super) fn set_builtin_function_length(
        &mut self,
        function: Value,
        length: f64,
    ) -> Result<(), JsError> {
        let atom = self.atom_state.length_atom;
        if self
            .own_property(function, atom)
            .and_then(|value| value.as_number())
            == Some(length)
        {
            return Ok(());
        }
        let key = PropertyKey::string(atom);
        self.set_property_attributes(function, key, length_attributes(true));
        self.set_property(function, atom, Value::number(length))?;
        self.set_property_attributes(function, key, length_attributes(false));
        Ok(())
    }

    pub(super) fn shadow_realm_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ShadowRealmEvaluate => self.shadow_realm_evaluate(p, this, args),
            Native::ShadowRealmImportValue => self.shadow_realm_import_value(p, this, args),
            Native::ShadowRealmImportValueFulfilled => self.shadow_realm_import_fulfilled(p, args),
            Native::ShadowRealmWrappedFunction => self.call_shadow_wrapped_function(p, args),
            _ => Err(JsError("invalid ShadowRealm native".into())),
        }
    }

    fn shadow_realm_evaluate(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(Cell::ShadowRealm {
            caller_global,
            realm_global,
            ..
        }) = self.core.heap.get(this)
        else {
            return Err(self.type_error(
                p,
                "ShadowRealm.prototype.evaluate called on incompatible receiver".into(),
            ));
        };
        let (caller_global, realm_global) = (*caller_global, *realm_global);
        let evaluation_caller = self.core.realm.globals;
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        let Some(source) = self.core.heap.string(source) else {
            return self.with_realm_type_error(
                p,
                caller_global,
                "ShadowRealm.prototype.evaluate requires a string",
            );
        };
        let source = source.host_string().to_owned();
        self.require_source_compilation(p)?;
        let source_is_invalid = self.shadow_source_is_invalid(&source);
        let result = self.eval_in_shadow_realm(p, realm_global, &source);
        self.settle_shadow_evaluation(
            p,
            result,
            caller_global,
            evaluation_caller,
            source_is_invalid,
        )
    }

    /// Evaluates `source` as a script of the realm `realm_global`.
    fn eval_in_shadow_realm(
        &mut self,
        p: &ResidualProgram,
        realm_global: Value,
        source: &str,
    ) -> Result<Value, JsError> {
        let prior_global = self.switch_realm_global(realm_global);
        let result = self.eval_global_script(p, source, false);
        self.switch_realm_global(prior_global);
        result
    }

    /// Whether `source` does not compile as a ShadowRealm script.
    #[cfg(feature = "jit")]
    fn shadow_source_is_invalid(&self, source: &str) -> bool {
        crate::Engine::specialize_eval_with_context(
            source,
            "<ShadowRealm>",
            self,
            false,
            crate::compile::EvalContext::default(),
            &[],
            &[],
            None,
        )
        .is_err()
    }

    /// An execution-only build (no `jit`) compiles no source at run time.
    #[cfg(not(feature = "jit"))]
    fn shadow_source_is_invalid(&self, _source: &str) -> bool {
        false
    }

    /// The caller's view of a ShadowRealm evaluation: a callable is wrapped, a primitive passes,
    /// and an object or a throw becomes a TypeError (a SyntaxError for an invalid source).
    fn settle_shadow_evaluation(
        &mut self,
        p: &ResidualProgram,
        result: Result<Value, JsError>,
        caller_global: Value,
        evaluation_caller: Value,
        source_is_invalid: bool,
    ) -> Result<Value, JsError> {
        match result {
            Ok(value) if self.is_function(value) => {
                self.wrap_shadow_callable(p, value, evaluation_caller)
            }
            Ok(value) if !self.is_object_like(value) => Ok(value),
            Ok(_) => {
                let prior_global = self.switch_realm_global(caller_global);
                let error =
                    self.type_error(p, "ShadowRealm evaluation must return a primitive".into());
                self.switch_realm_global(prior_global);
                Err(error)
            }
            Err(error) => {
                if source_is_invalid {
                    return self.with_realm_syntax_error(p, caller_global, error.to_string());
                }
                let prior_global = self.switch_realm_global(caller_global);
                let _ = error;
                let error = self.type_error(p, "ShadowRealm evaluation threw an exception".into());
                self.switch_realm_global(prior_global);
                Err(error)
            }
        }
    }

    /// Installs the host formatter of the new realm `global_root` and allocates the ShadowRealm object over it.
    fn finish_shadow_realm(
        &mut self,
        global_root: crate::heap::RootId,
        prototype_root: crate::heap::RootId,
        caller_root: crate::heap::RootId,
    ) -> Result<Value, JsError> {
        let formatter = self.initialize_host_shadow_realm(global_root)?;
        let global = self.core.heap.root_value(global_root).unwrap();
        self.core
            .realm
            .intrinsics
            .error_intrinsics
            .get_mut(&global)
            .expect("new realm Error intrinsics")
            .host_formatter = formatter;
        let prototype = self.core.heap.root_value(prototype_root).unwrap();
        let caller_global = self.core.heap.root_value(caller_root).unwrap();
        Ok(self.core.heap.alloc(Cell::ShadowRealm {
            object: Box::new(Self::empty_object(prototype)),
            caller_global,
            realm_global: global,
        }))
    }

    pub(super) fn construct_shadow_realm(
        &mut self,
        p: &ResidualProgram,
        new_target: Value,
    ) -> Result<Value, JsError> {
        let prototype = self.prototype_from_new_target(p, new_target, |vm, p, realm| {
            vm.realm_constructor_prototype(p, realm, "ShadowRealm", None)
        })?;
        let prototype_root = self.core.heap.root(prototype);
        let caller_root = self.core.heap.root(self.core.realm.globals);
        let result = (|| {
            let realm_record = self.create_realm(p)?;
            let record_root = self.core.heap.root(realm_record);
            let global_atom = self.intern_atom("global");
            let global = self.get_property(p, realm_record, global_atom);
            self.core.heap.release_root(record_root);
            let global_root = self.core.heap.root(global?);
            let result = self.finish_shadow_realm(global_root, prototype_root, caller_root);
            self.core.heap.release_root(global_root);
            result
        })();
        self.core.heap.release_root(caller_root);
        self.core.heap.release_root(prototype_root);
        result
    }
}

/// The attributes of a builtin function's `length`: non-enumerable and configurable, writable
/// only while it is being set.
fn length_attributes(writable: bool) -> PropertyAttributes {
    PropertyAttributes {
        writable,
        enumerable: false,
        configurable: true,
        accessor: false,
        getter: None,
        setter: None,
    }
}
