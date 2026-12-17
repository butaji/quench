//! Switching the active realm: its global, the realm-following fields it parks, and its promise intrinsics.

use super::*;

// One list binds each field to its intrinsic for every transition. Parking and
// restoring copy fields directly. Only a cold switch consults the realm table.
macro_rules! realm_prototypes {
    ($($field:ident => $native:ident),+ $(,)?) => {
        pub(super) struct RealmPrototypes {
            $($field: Value,)+
        }

        crate::snapshot::snap_struct!(RealmPrototypes { $($field),+ });

        impl RealmPrototypes {
            fn capture(active: &Prototypes) -> Self {
                Self { $($field: active.$field,)+ }
            }

            fn restore(&self, vm: &mut Vm, global: Value) {
                $(
                    debug_assert!(vm.realm.intrinsics.builtin_prototypes
                        .get(&(global, Native::$native))
                        .is_none_or(|&value| value == self.$field));
                    vm.proto.$field = self.$field;
                )+
            }

            fn follow(vm: &mut Vm, global: Value) {
                $(
                    if let Some(&value) = vm.realm.intrinsics.builtin_prototypes
                        .get(&(global, Native::$native))
                    {
                        vm.proto.$field = value;
                    }
                )+
            }

            pub(in crate::vm) fn for_each_value(&self, mut visit: impl FnMut(Value)) {
                $(visit(self.$field);)+
            }
        }
    };
}

realm_prototypes! {
    object => Object,
    function => Function,
    array => Array,
    string => String,
    number => Number,
    promise => Promise,
    map => Map,
    set => Set,
    regexp => RegExp,
}

impl Vm {
    /// Retire weak callee bindings at their lifetime-changing edge.
    pub(in crate::vm) fn clear_call_targets(&mut self) {
        self.call.targets.clear();
        self.call.construct_targets.clear();
    }

    /// Makes `global`'s realm current, carrying each realm's global lexical
    /// scope with it; returns the previous realm's global.
    #[inline]
    pub fn switch_realm_global(&mut self, global: Value) -> Value {
        let previous = self.realm.globals;
        if previous != global {
            self.swap_realm_global(previous, global);
        }
        previous
    }

    #[cold]
    #[inline(never)]
    pub(in crate::vm) fn swap_realm_global(&mut self, previous: Value, global: Value) {
        self.clear_call_targets();
        // A native of the realm being left is not the next realm's own.
        self.proof.realm_native.forget();
        // SAFETY: native lane bodies invoke no guest callbacks/realm switches.
        unsafe {
            self.programs.retire_native_calls_across_realms();
        }
        let parked = self.park_leaving_realm(previous, global);
        self.realm.globals = global;
        // A realm switch is a generation change: the lane's targets and memos of the realm left are stale,
        // and a run the switch was made in continues under the new generation.
        self.lane_stack.enter_generation(global);
        crate::vm::engine_calls::retire_running_lane_context();
        let state = match parked {
            Some(parked) => self.unpark_realm_fields(global, parked),
            None => {
                self.follow_realm_fields(global);
                self.realm.take_inactive(global).unwrap_or_default()
            }
        };
        self.realm.install_lexical(state);
    }

    /// Parks the realm `previous` being left. Returns the realm parked for `global` when it is the
    /// one parked last; a different realm parked there has its global lexical state stored under
    /// its global instead.
    pub(in crate::vm) fn park_leaving_realm(
        &mut self,
        previous: Value,
        global: Value,
    ) -> Option<ParkedRealm> {
        let prototypes = RealmPrototypes::capture(&self.proto);
        let leaving = ParkedRealm::new(
            previous,
            self.realm.take_lexical(),
            prototypes,
            self.proto.promise_constructor,
        );
        match self.realm.replace_parked(leaving) {
            Some(parked) if parked.global() == global => Some(parked),
            Some(parked) => {
                self.realm
                    .store_inactive(parked.global(), parked.into_state());
                None
            }
            None => None,
        }
    }

    /// Restores the realm-following fields `parked` held for `global`, which the switch makes
    /// active again; its global lexical state.
    ///
    /// Natives are shared by every realm and allocate from these fields, so the fields follow
    /// the active realm: a native called from a realm builds that realm's objects.
    pub(in crate::vm) fn unpark_realm_fields(
        &mut self,
        global: Value,
        parked: ParkedRealm,
    ) -> GlobalLexicalState {
        parked.prototypes.restore(self, global);
        debug_assert!(
            self.realm
                .intrinsics
                .promise_constructors
                .get(&global)
                .is_none_or(|intrinsic| *intrinsic == parked.promise_constructor)
        );
        self.proto.promise_constructor = parked.promise_constructor;
        parked.into_state()
    }

    /// Points the realm-following fields at `global`'s intrinsics, read from the intrinsics
    /// table. A realm without a `Promise` yet leaves its promise fields null, as the table's
    /// absent entry read before; the other fields keep what they held.
    pub(in crate::vm) fn follow_realm_fields(&mut self, global: Value) {
        self.proto.promise = Value::NULL;
        RealmPrototypes::follow(self, global);
        self.proto.promise_constructor = self
            .realm
            .intrinsics
            .promise_constructors
            .get(&global)
            .copied()
            .unwrap_or(Value::NULL);
    }

    /// Records `global`'s intrinsic `%Promise%` and `%Promise.prototype%`, which the
    /// intrinsics table just took, in the fields that follow it: the VM's while `global` is
    /// active, the parked realm's while it is parked; any other realm's are read from the
    /// table when it becomes active (`follow_realm_fields`).
    pub(in crate::vm) fn note_realm_promise(
        &mut self,
        global: Value,
        constructor: Value,
        prototype: Value,
    ) {
        if global == self.realm.globals {
            self.proto.promise_constructor = constructor;
            self.proto.promise = prototype;
        } else if let Some(parked) = self.realm.parked_of_mut(global) {
            parked.promise_constructor = constructor;
            parked.prototypes.promise = prototype;
        }
    }
}
