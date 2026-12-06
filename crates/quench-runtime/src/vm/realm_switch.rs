//! Switching the active realm: its global, the realm-following fields it parks, and its promise intrinsics.

use super::*;

impl Vm {
    /// Retire weak callee bindings and frameless admissions at their lifetime-changing edge.
    pub(in crate::vm) fn clear_call_targets(&mut self) {
        self.lanes.call_targets.clear();
        self.lanes.construct_targets.clear();
        self.lanes.frameless.clear();
    }

    /// Makes `global`'s realm current, carrying each realm's global lexical
    /// scope with it; returns the previous realm's global.
    #[inline]
    pub fn switch_realm_global(&mut self, global: Value) -> Value {
        let previous = self.core.realm.globals;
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
        self.lanes.realm_native_proofs.forget();
        // SAFETY: native lane bodies invoke no guest callbacks/realm switches.
        unsafe {
            self.program_state
                .programs
                .retire_native_calls_across_realms();
        }
        let parked = self.park_leaving_realm(previous, global);
        self.core.realm.globals = global;
        let state = match parked {
            Some(parked) => self.unpark_realm_fields(global, parked),
            None => {
                self.follow_realm_fields(global);
                self.core
                    .realm
                    .global_lexical_states
                    .remove(&global)
                    .unwrap_or_default()
            }
        };
        self.core.realm.global_lexical_declarations = state.declarations;
        self.core.realm.global_lexical_bindings = state.bindings;
        self.core.realm.immutable_global_lexical_bindings = state.immutable_bindings;
    }

    /// Parks the realm `previous` being left. Returns the realm parked for `global` when it is the
    /// one parked last; a different realm parked there has its global lexical state stored under
    /// its global instead.
    pub(in crate::vm) fn park_leaving_realm(
        &mut self,
        previous: Value,
        global: Value,
    ) -> Option<ParkedRealm> {
        let leaving = ParkedRealm {
            global: previous,
            state: GlobalLexicalState {
                declarations: std::mem::take(&mut self.core.realm.global_lexical_declarations),
                bindings: std::mem::take(&mut self.core.realm.global_lexical_bindings),
                immutable_bindings: std::mem::take(
                    &mut self.core.realm.immutable_global_lexical_bindings,
                ),
            },
            prototypes: REALM_FOLLOWING_PROTOTYPES
                .map(|native| *self.realm_prototype_field(native)),
            promise_constructor: self.prototypes.promise_constructor,
        };
        match self.core.realm.parked.replace(leaving) {
            Some(parked) if parked.global == global => Some(parked),
            parked => {
                if let Some(parked) = parked {
                    self.core
                        .realm
                        .global_lexical_states
                        .insert(parked.global, parked.state);
                }
                None
            }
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
        for (native, prototype) in REALM_FOLLOWING_PROTOTYPES
            .into_iter()
            .zip(parked.prototypes)
        {
            debug_assert!(
                self.core
                    .realm
                    .intrinsics
                    .builtin_prototypes
                    .get(&(global, native))
                    .is_none_or(|intrinsic| *intrinsic == prototype)
            );
            *self.realm_prototype_field(native) = prototype;
        }
        debug_assert!(
            self.core
                .realm
                .intrinsics
                .promise_constructors
                .get(&global)
                .is_none_or(|intrinsic| *intrinsic == parked.promise_constructor)
        );
        self.prototypes.promise_constructor = parked.promise_constructor;
        parked.state
    }

    /// Points the realm-following fields at `global`'s intrinsics, read from the intrinsics
    /// table. A realm without a `Promise` yet leaves its promise fields null, as the table's
    /// absent entry read before; the other fields keep what they held.
    pub(in crate::vm) fn follow_realm_fields(&mut self, global: Value) {
        for native in REALM_FOLLOWING_PROTOTYPES {
            if let Some(&prototype) = self
                .realm
                .intrinsics
                .builtin_prototypes
                .get(&(global, native))
            {
                *self.realm_prototype_field(native) = prototype;
            } else if native == Native::Promise {
                self.prototypes.promise_proto = Value::NULL;
            }
        }
        self.prototypes.promise_constructor = self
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
        if global == self.core.realm.globals {
            self.prototypes.promise_constructor = constructor;
            self.prototypes.promise_proto = prototype;
        } else if let Some(parked) = self
            .realm
            .parked
            .as_mut()
            .filter(|parked| parked.global == global)
        {
            parked.promise_constructor = constructor;
            let index = REALM_FOLLOWING_PROTOTYPES
                .iter()
                .position(|&native| native == Native::Promise);
            parked.prototypes[index.expect("Promise follows the active realm")] = prototype;
        }
    }

    /// The VM field holding the active realm's `native.prototype`.
    pub(in crate::vm) fn realm_prototype_field(&mut self, native: Native) -> &mut Value {
        match native {
            Native::Object => &mut self.prototypes.object_proto,
            Native::Function => &mut self.prototypes.function_proto,
            Native::Array => &mut self.prototypes.array_proto,
            Native::String => &mut self.prototypes.string_proto,
            Native::Promise => &mut self.prototypes.promise_proto,
            Native::Map => &mut self.prototypes.map_proto,
            Native::Set => &mut self.prototypes.set_proto,
            Native::RegExp => &mut self.prototypes.regexp_proto,
            _ => unreachable!("only these prototypes follow the active realm"),
        }
    }
}
