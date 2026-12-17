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

/// One ordered set of names drives both publication and first demand.
/// Each member has an independent phase, but all share one realm initializer.
pub(in crate::vm) trait LazyFamily: Sized {
    const INITIALIZER: Native;

    fn members() -> impl Iterator<Item = (&'static str, Self)>;

    fn publish(vm: &mut Vm, program: &ResidualProgram) -> Result<(), JsError> {
        Self::publish_members(vm, program, Self::members())
    }

    fn publish_members(
        vm: &mut Vm,
        program: &ResidualProgram,
        members: impl Iterator<Item = (&'static str, Self)>,
    ) -> Result<(), JsError> {
        let global = vm.realm.globals;
        let initializer = vm.native_in(Self::INITIALIZER, Value::NULL, Some(global));
        vm.with_call_roots([initializer], |vm| {
            for (name, _) in members {
                vm.define_lazy_builtin_namespace(program, global, name, initializer)?;
            }
            Ok(())
        })
    }

    fn demand(vm: &mut Vm, args: &[Value]) -> Result<(&'static str, Self), JsError> {
        let atom = args.get(1).and_then(|&key| vm.string_key_atom(key));
        Self::members()
            .find(|(name, _)| atom.is_some() && atom == vm.lookup_atom(name))
            .ok_or_else(|| JsError("lazy initializer names no family member".into()))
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
}
