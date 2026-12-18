//! One initializer for independently demanded constructors. Publish each
//! group at its original position in the realm's global key order.

use super::lazy_namespace::LazyFamily;
use super::*;

#[derive(Clone, Copy)]
enum Constructor {
    Weak(WeakConstructor),
    ShadowRealm,
    Stack,
    AsyncStack,
}

#[derive(Clone, Copy)]
pub(in crate::vm) enum WeakConstructor {
    Set,
    Ref,
}

pub(in crate::vm) struct Group(&'static [(Atom, Constructor)]);

pub(in crate::vm) const WEAK: Group = Group(&[
    (crate::vm::static_atoms::static_atom!("WeakSet"), Constructor::Weak(WeakConstructor::Set)),
    (crate::vm::static_atoms::static_atom!("WeakRef"), Constructor::Weak(WeakConstructor::Ref)),
]);
pub(in crate::vm) const SHADOW: Group = Group(&[(crate::vm::static_atoms::static_atom!("ShadowRealm"), Constructor::ShadowRealm)]);
pub(in crate::vm) const STACKS: Group = Group(&[
    (crate::vm::static_atoms::static_atom!("DisposableStack"), Constructor::Stack),
    (crate::vm::static_atoms::static_atom!("AsyncDisposableStack"), Constructor::AsyncStack),
]);

impl Group {
    pub(in crate::vm) fn publish(&self, vm: &mut Vm, p: &ResidualProgram) -> Result<(), JsError> {
        Constructor::publish_members(vm, p, self.0.iter().copied())
    }
}

impl LazyFamily for Constructor {
    const INITIALIZER: Native = Native::LazyConstructorInitialize;

    fn members() -> impl Iterator<Item = (Atom, Self)> {
        [WEAK, SHADOW, STACKS].into_iter().flat_map(|group| group.0.iter().copied())
    }
}

impl Vm {
    pub(in crate::vm) fn install_lazy_constructor(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<(), JsError> {
        let (name, member) = Constructor::demand(self, args)?;
        let global = self.realm.globals;
        let parent = self.proto.object;
        let (constructor, prototype) = match member {
            Constructor::Weak(weak) => self.build_weak_constructor(p, name, weak)?,
            Constructor::ShadowRealm => {
                let ctor = self.native_value(Native::ShadowRealm);
                let proto = self.install_shadow_realm_for_realm(p, global, ctor, parent)?;
                self.proto.shadow_realm = proto;
                (ctor, proto)
            }
            Constructor::Stack => {
                let ctor = self.native_value(Native::DisposableStack);
                (ctor, self.install_sync_disposable_stack(p, global, parent, ctor)?)
            }
            Constructor::AsyncStack => {
                let ctor = self.native_value(Native::AsyncDisposableStack);
                (ctor, self.install_async_disposable_stack(p, global, parent, ctor)?)
            }
        };
        self.seal_initialized_intrinsic(constructor);
        self.seal_initialized_intrinsic(prototype);
        Ok(())
    }
}
