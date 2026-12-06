//! embedding API: module replacement.

use super::*;

impl Vm {
    pub(crate) fn evaluate_module_sync(
        &mut self,
        module: &crate::ModuleSource,
    ) -> Result<crate::SynchronousModule<Value>, JsError> {
        let program = self.embedding_program()?;
        self.synchronous_module_namespace(&program, module)
    }

    /// Hold back `module`'s evaluated record so evaluating it again builds a new one; false
    /// when it has no evaluated record or one is already held back.
    pub(crate) fn begin_module_replacement(&mut self, module: &crate::ModuleSource) -> bool {
        let key = super::super::module_graph::module_cache_key(&module.name, "javascript");
        let promise = &mut self.core.realm.promise;
        if promise.module_replacements.contains_key(&key)
            || !promise.modules.get(&key).is_some_and(|record| {
                record.phase() == super::super::module::ModulePhase::Evaluated
            })
        {
            return false;
        }
        let record = promise
            .modules
            .remove(&key)
            .expect("an evaluated record was found");
        promise.module_replacements.insert(key, record);
        true
    }

    /// Keep the replacement record and release the held-back one.
    pub(crate) fn commit_module_replacement(&mut self, name: &str) {
        let key = super::super::module_graph::module_cache_key(name, "javascript");
        self.core.realm.promise.module_replacements.remove(&key);
    }

    /// Restore the held-back record in place of whatever the replacement left.
    pub(crate) fn rollback_module_replacement(&mut self, name: &str) {
        let key = super::super::module_graph::module_cache_key(name, "javascript");
        if let Some(record) = self.core.realm.promise.module_replacements.remove(&key) {
            self.core.realm.promise.modules.insert(key, record);
        }
    }

    pub(crate) fn module_namespace_with_export_rooted(
        &mut self,
        namespace: RootId,
        name: &str,
        value: RootId,
    ) -> Result<Value, JsError> {
        let namespace = self.embedding_value(namespace)?;
        let value = self.embedding_value(value)?;
        let program = self.embedding_program()?;
        self.module_namespace_with_export(&program, namespace, name, value)
    }
}
