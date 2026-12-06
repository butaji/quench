//! ShadowRealm: imports.

use super::*;

impl Vm {
    pub(super) fn shadow_realm_import_value(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(Cell::ShadowRealm { realm_global, .. }) = self.core.heap.get(this) else {
            return Err(self.type_error(
                p,
                "ShadowRealm.prototype.importValue called on incompatible receiver".into(),
            ));
        };
        let realm_global = *realm_global;
        let specifier = args.first().copied().unwrap_or(Value::UNDEFINED);
        let specifier = self.to_string(p, specifier)?;
        let Some(export_name) = args.get(1).copied() else {
            return Err(self.type_error(
                p,
                "ShadowRealm.prototype.importValue export name must be a string".into(),
            ));
        };
        if !self.core.heap.is_string(export_name) {
            return Err(self.type_error(
                p,
                "ShadowRealm.prototype.importValue export name must be a string".into(),
            ));
        }
        let caller_global = self.core.realm.globals;
        self.start_shadow_realm_import(
            p,
            realm_global,
            caller_global,
            specifier.into(),
            export_name,
        )
    }

    pub(super) fn start_shadow_realm_import(
        &mut self,
        p: &ResidualProgram,
        realm_global: Value,
        caller_global: Value,
        specifier: JsString,
        export_name: Value,
    ) -> Result<Value, JsError> {
        let specifier = self.core.heap.alloc_string(specifier);
        let prior_global = self.switch_realm_global(realm_global);
        let import = self.call_native(p, Native::DynamicImport, Value::UNDEFINED, &[specifier]);
        self.switch_realm_global(prior_global);
        let import = import?;
        let import_root = self.core.heap.root(import);
        let result = (|| {
            let on_fulfilled =
                self.shadow_realm_import_handler(export_name, caller_global, false)?;
            let on_rejected = self.shadow_realm_import_handler(export_name, caller_global, true)?;
            let then_atom = self.intern_atom("then");
            let then = self.get_property(p, import, then_atom)?;
            self.call_value(p, then, import, &[on_fulfilled, on_rejected])
        })();
        self.core.heap.release_root(import_root);
        result
    }

    pub(super) fn shadow_realm_import_handler(
        &mut self,
        export_name: Value,
        caller_global: Value,
        rejected: bool,
    ) -> Result<Value, JsError> {
        let env = self.object();
        let export_atom = self.intern_atom("\0quench:shadow-export-name");
        let caller_atom = self.intern_atom("\0quench:shadow-import-caller");
        let rejected_atom = self.intern_atom("\0quench:shadow-import-rejected");
        self.set_property(env, export_atom, export_name)?;
        self.set_property(env, caller_atom, caller_global)?;
        self.set_property(
            env,
            rejected_atom,
            if rejected { Value::TRUE } else { Value::FALSE },
        )?;
        Ok(self.native_with_realm(Native::ShadowRealmImportValueFulfilled, env, caller_global))
    }

    pub(super) fn shadow_realm_import_fulfilled(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let env = self.active_native_env().unwrap_or(Value::NULL);
        let export_atom = self.intern_atom("\0quench:shadow-export-name");
        let caller_atom = self.intern_atom("\0quench:shadow-import-caller");
        let rejected_atom = self.intern_atom("\0quench:shadow-import-rejected");
        let export_name = self
            .own_property(env, export_atom)
            .unwrap_or(Value::UNDEFINED);
        let caller = self
            .own_property(env, caller_atom)
            .unwrap_or(self.core.realm.globals);
        if self
            .own_property(env, rejected_atom)
            .is_some_and(|value| self.truthy(value))
        {
            return self.with_realm_type_error(p, caller, "ShadowRealm import failed");
        }
        let namespace = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.shadow_realm_export_value(p, namespace, export_name, caller)
    }

    /// The export `export_name` of the imported `namespace`, as `caller`'s realm takes it.
    fn shadow_realm_export_value(
        &mut self,
        p: &ResidualProgram,
        namespace: Value,
        export_name: Value,
        caller: Value,
    ) -> Result<Value, JsError> {
        let descriptor = self.object_get_own_property_descriptor(p, &[namespace, export_name])?;
        if descriptor.is_undefined() {
            return self.with_realm_type_error(p, caller, "ShadowRealm export not found");
        }
        let Some(export_name) = self.core.heap.string(export_name).cloned() else {
            return self.with_realm_type_error(p, caller, "ShadowRealm export not found");
        };
        let export_atom = self.intern_js_atom(&export_name);
        let value = self.get_property(p, namespace, export_atom)?;
        self.cross_shadow_value(
            p,
            value,
            caller,
            "ShadowRealm imported value must be primitive or callable",
        )
    }
}
