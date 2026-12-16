//! Realm builtin installation: lazy namespace.

use super::*;

/// The global whose lazy family builds `native`'s realm prototype, for natives that need the
/// prototype before script has read the global (`Vm::intrinsic_builtin_prototype`).
pub(in crate::vm) fn lazy_constructor_global(native: Native) -> Option<&'static str> {
    match native {
        Native::Date => Some("Date"),
        _ => crate::heap::TypedArrayKind::of_constructor(native)
            .filter(|&kind| kind != crate::heap::TypedArrayKind::Uint8)
            .map(crate::heap::TypedArrayKind::name),
    }
}

impl Vm {
    pub(in crate::vm) fn install_lazy_builtin_namespace(
        &mut self,
        program: &ResidualProgram,
        name: &str,
        initializer: Native,
    ) -> Result<(), JsError> {
        let initializer = self.native_in(initializer, Value::NULL, Some(self.realm.globals));
        let global = self.realm.globals;
        self.define_lazy_builtin_namespace(program, global, name, initializer)
    }

    /// Materializes the current realm's global `name` when it is still a pending lazy member,
    /// before a native reads an intrinsic that the global's initializer builds.
    pub(in crate::vm) fn materialize_global_intrinsic(
        &mut self,
        program: &ResidualProgram,
        name: &str,
    ) -> Result<(), JsError> {
        let global = self.realm.globals;
        let atom = self.intern_atom(name);
        self.materialize_lazy_data_property(program, global, PropertyKey::string(atom))
    }

    /// Defines `holder.name` as a lazy namespace that the `initializer` function builds when
    /// first observed. A realm's own initializer is a native of that realm, so it builds the
    /// namespace in the realm owning `holder`.
    pub(in crate::vm) fn define_lazy_builtin_namespace(
        &mut self,
        program: &ResidualProgram,
        holder: Value,
        name: &str,
        initializer: Value,
    ) -> Result<(), JsError> {
        self.define_lazy_names(program, holder, [(name, false)].into_iter(), false, initializer)?;
        let atom = self.intern_atom(name);
        self.keep_lazy_intrinsics(holder, PropertyKey::string(atom));
        Ok(())
    }
}
