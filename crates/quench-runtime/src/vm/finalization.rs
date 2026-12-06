use super::*;
use crate::heap::{FinalizationEntries, FinalizationEntry, WeakHandle};

pub(super) const fn finalization_native_length(native: Native) -> Option<f64> {
    Some(match native {
        Native::FinalizationRegistry => 1.0,
        Native::FinalizationRegistryRegister => 2.0,
        Native::FinalizationRegistryUnregister => 1.0,
        _ => return None,
    })
}

/// The methods of `FinalizationRegistry.prototype`, in the order they are installed.
const REGISTRY_METHODS: [(&str, Native); 2] = [
    ("register", Native::FinalizationRegistryRegister),
    ("unregister", Native::FinalizationRegistryUnregister),
];

impl Vm {
    pub(super) fn is_finalization_native(native: Native) -> bool {
        matches!(
            native,
            Native::FinalizationRegistryRegister | Native::FinalizationRegistryUnregister
        )
    }

    /// Makes the `prototype` property of `target` fixed: neither writable, enumerable nor
    /// configurable.
    fn seal_prototype_slot(&mut self, target: Value) {
        let prototype_atom = self.prototype_atom();
        self.set_property_attributes(
            target,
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
    }

    pub(super) fn install_finalization_registry(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let registry = self.native_value(Native::FinalizationRegistry);
        self.set_builtin_function_name(registry, "FinalizationRegistry")?;
        let prototype = self.object();
        self.prototypes.finalization_registry_proto = prototype;
        self.set_builtin_value_named(registry, "prototype", prototype)?;
        self.seal_prototype_slot(registry);
        self.set_builtin_value_named(prototype, "constructor", registry)?;
        self.install_builtin_to_string_tag(prototype, "FinalizationRegistry")?;
        for (name, native) in REGISTRY_METHODS {
            self.set_builtin_named(program, prototype, name, native)?;
        }
        self.seal_initialized_intrinsic(registry);
        self.seal_initialized_intrinsic(prototype);
        self.global(program, "FinalizationRegistry", registry)
    }

    pub(super) fn install_finalization_registry_for_realm(
        &mut self,
        global: Value,
        object_prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_with_realm(Native::FinalizationRegistry, global, global);
        let prototype = self
            .core
            .heap
            .alloc_object(Self::empty_object(object_prototype));
        self.set_builtin_function_name(constructor, "FinalizationRegistry")?;
        self.set_builtin_value_named(constructor, "prototype", prototype)?;
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.seal_prototype_slot(constructor);
        self.install_builtin_to_string_tag(prototype, "FinalizationRegistry")?;
        self.install_realm_registry_methods(global, prototype)?;
        let name = self.intern_atom("FinalizationRegistry");
        self.set_property_with_attributes(
            global,
            name,
            constructor,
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

    /// Installs the methods of `FinalizationRegistry.prototype` for the realm whose `global` it is.
    fn install_realm_registry_methods(
        &mut self,
        global: Value,
        prototype: Value,
    ) -> Result<(), JsError> {
        for (name, native) in REGISTRY_METHODS {
            let method = self.native_with_realm(native, global, global);
            self.set_builtin_function_name(method, name)?;
            self.set_builtin_value_named(prototype, name, method)?;
        }
        Ok(())
    }

    pub(super) fn construct_finalization_registry_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.core.heap.is_function_value(callback)
            && !matches!(self.core.heap.get(callback), Some(Cell::Proxy { .. }))
        {
            return Err(self.type_error(p, "FinalizationRegistry callback is not callable".into()));
        }
        let prototype_atom = self.prototype_atom();
        let candidate = self.constructor_prototype_value(p, new_target)?;
        let prototype = if self.object_data(candidate).is_some() {
            candidate
        } else {
            let realm = self
                .heap
                .function(new_target)
                .map_or(self.core.realm.globals, |function| {
                    self.record_realm(function)
                });
            let constructor_atom = self.intern_atom("FinalizationRegistry");
            let realm_constructor = self.get_property(p, realm, constructor_atom)?;
            let realm_prototype = self.get_property(p, realm_constructor, prototype_atom)?;
            if self.object_data(realm_prototype).is_some() {
                realm_prototype
            } else {
                self.prototypes.finalization_registry_proto
            }
        };
        Ok(self.core.heap.alloc(Cell::FinalizationRegistry {
            object: Box::new(Self::empty_object(prototype)),
            callback,
            entries: Box::new(FinalizationEntries::default()),
        }))
    }

    #[quench_macros::test_visible]
    pub(super) fn call_finalization_registry_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::FinalizationRegistryRegister => self.register_finalization_entry(p, this, args),
            Native::FinalizationRegistryUnregister => {
                self.unregister_finalization_entries(p, this, args)
            }
            _ => Err(self.type_error(p, "invalid finalization native".into())),
        }
    }

    /// `FinalizationRegistry.prototype.register`: records the target, held value and optional
    /// unregister token of an entry in the registry `this`.
    fn register_finalization_entry(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let target_value = self.weak_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let target = self
            .heap
            .weak_handle(target_value)
            .ok_or_else(|| JsError("FinalizationRegistry target is not live".into()))?;
        let held = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        if self.same_value(target_value, held) {
            return Err(self.type_error(
                p,
                "FinalizationRegistry target and held value must differ".into(),
            ));
        }
        let token = self.register_token_handle(p, args)?;
        let Some(Cell::FinalizationRegistry { entries, .. }) = self.core.heap.get_mut(this) else {
            return Err(self.type_error(p, "invalid FinalizationRegistry receiver".into()));
        };
        entries.push(FinalizationEntry {
            target,
            held,
            token,
        });
        Ok(Value::UNDEFINED)
    }

    /// The handle of the unregister token that `register` was given, if any.
    fn register_token_handle(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Option<WeakHandle>, JsError> {
        let Some(value) = args
            .get(UNREGISTER_TOKEN_ARGUMENT)
            .copied()
            .filter(|value| !value.is_undefined())
        else {
            return Ok(None);
        };
        let value = self.weak_key(p, value)?;
        self.core
            .heap
            .weak_handle(value)
            .ok_or_else(|| JsError("FinalizationRegistry unregister token is not live".into()))
            .map(Some)
    }

    /// `FinalizationRegistry.prototype.unregister`: removes the entries of the registry `this`
    /// whose unregister token is `args[0]`.
    fn unregister_finalization_entries(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let token = self.weak_key(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let Some(token) = self.core.heap.weak_handle(token) else {
            return Ok(Value::FALSE);
        };
        let Some(Cell::FinalizationRegistry { entries, .. }) = self.core.heap.get_mut(this) else {
            return Err(self.type_error(p, "invalid FinalizationRegistry receiver".into()));
        };
        let before = entries.len();
        entries.retain(|entry| entry.token != Some(token));
        Ok(if entries.len() != before {
            Value::TRUE
        } else {
            Value::FALSE
        })
    }
}

include!("disposal.rs");
include!("relational.rs");
#[path = "relational/has_instance.rs"]
mod relational_has_instance;
