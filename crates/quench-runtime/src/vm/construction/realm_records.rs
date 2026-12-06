//! Function construction: realm records.

use super::*;

/// Where a function's realm comes from: its bound target, its own realm, a revoked proxy, a
/// proxy's target, or the current realm.
enum Origin {
    Bound(Value),
    Own(Value),
    Revoked,
    Proxied(Value),
    Current,
}

impl Vm {
    /// The creation realm of a function record: its override, else the main realm.
    #[inline(always)]
    pub fn record_realm(&self, record: &FunctionRecord) -> Value {
        record.realm_override().unwrap_or(self.core.main_realm)
    }

    /// `record` as a function created in `realm`: only a realm other than the main one (and an
    /// explicit `Value::NULL`) is stored, as an override.
    pub(in crate::vm) fn in_realm_record(
        &mut self,
        mut record: FunctionRecord,
        realm: Value,
    ) -> FunctionRecord {
        if realm != self.core.main_realm {
            self.core
                .heap
                .set_function_realm_override(&mut record, realm);
        }
        record
    }

    /// Allocates `record` as a function created in `realm` (`in_realm_record`).
    pub(in crate::vm) fn alloc_function_in(
        &mut self,
        record: FunctionRecord,
        realm: Value,
    ) -> Value {
        let record = self.in_realm_record(record, realm);
        self.core.heap.alloc_function(record)
    }

    pub fn function_realm(
        &mut self,
        p: &ResidualProgram,
        function: Value,
    ) -> Result<Value, JsError> {
        // Only the fields that decide the realm are copied out; the cell itself stays put.
        let origin = match (
            self.core.heap.function(function),
            self.core.heap.get(function),
        ) {
            (
                Some(FunctionRecord {
                    kind: FunctionKind::Native(Native::FunctionBoundCall),
                    env,
                    ..
                }),
                _,
            ) => Origin::Bound(*env),
            (Some(record), _) => Origin::Own(self.record_realm(record)),
            (None, Some(Cell::Proxy { handler, .. })) if handler.is_null() => Origin::Revoked,
            (None, Some(Cell::Proxy { target, .. })) => Origin::Proxied(*target),
            _ => Origin::Current,
        };
        match origin {
            Origin::Bound(env) => {
                let target_atom = self.atom_state.runtime_atoms.bound_target;
                let target = self
                    .own_property(env, target_atom)
                    .unwrap_or(Value::UNDEFINED);
                self.function_realm(p, target)
            }
            Origin::Own(realm) => Ok(realm),
            Origin::Revoked => Err(self.type_error(p, "cannot access a revoked proxy".into())),
            Origin::Proxied(target) => self.function_realm(p, target),
            Origin::Current => Ok(self.core.realm.globals),
        }
    }

    /// Notes that the active program's root starts another run (its root closure is made); from
    /// its second, `root_slot_written_once` answers for no slot.
    pub(in crate::vm) fn note_root_run(&self) {
        self.program_state
            .programs
            .note_root_run(self.program_state.active_program);
    }

    /// Whether root `slot` of `program` is written once while the root has run at most once
    /// (`ProgramStore::root_slot_written_once`): a read that found it initialized may keep the
    /// value for every later read.
    pub fn root_slot_written_once(&self, program: ProgramId, slot: u16) -> bool {
        self.program_state
            .programs
            .root_slot_written_once(program, slot)
    }

    /// `realm`'s `Object.prototype`: the VM field for the active realm, which follows it
    /// (`REALM_FOLLOWING_PROTOTYPES`), and the intrinsics table for any other.
    #[inline]
    pub fn realm_object_prototype(&self, realm: Value) -> Value {
        if realm == self.core.realm.globals {
            return self.prototypes.object_proto;
        }
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .get(&(realm, Native::Object))
            .copied()
            .unwrap_or(self.prototypes.object_proto)
    }

    /// `realm`'s `Function.prototype`, read as `realm_object_prototype` reads its object one.
    pub(in crate::vm) fn realm_function_prototype(&self, realm: Value) -> Value {
        if realm == self.core.realm.globals {
            return self.prototypes.function_proto;
        }
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .get(&(realm, Native::Function))
            .copied()
            .unwrap_or(self.prototypes.function_proto)
    }

    /// `realm`'s `Array.prototype`. The active realm's is the field that follows it
    /// (`Vm::realm_prototype_field`), read without the table.
    #[inline(always)]
    pub fn array_prototype_for_realm(&self, realm: Value) -> Value {
        if realm == self.core.realm.globals {
            return self.prototypes.array_proto;
        }
        self.array_prototype_in_table(realm)
    }

    #[inline(never)]
    pub(super) fn array_prototype_in_table(&self, realm: Value) -> Value {
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .get(&(realm, Native::Array))
            .copied()
            .unwrap_or(self.prototypes.array_proto)
    }

    /// The default prototype a constructor named `name` gives in `realm` by reading that realm's
    /// global `name` and its `prototype` (the Map, Set, Weak* and ShadowRealm constructors' form):
    /// where `intrinsic` is given, a `prototype` that is not an object falls back to it.
    pub(in crate::vm) fn realm_constructor_prototype(
        &mut self,
        p: &ResidualProgram,
        realm: Value,
        name: &str,
        intrinsic: Option<Value>,
    ) -> Result<Value, JsError> {
        let prototype_atom = self.prototype_atom();
        let name_atom = self.intern_atom(name);
        let constructor = self.get_property(p, realm, name_atom)?;
        let prototype = self.get_property(p, constructor, prototype_atom)?;
        Ok(match intrinsic {
            Some(intrinsic) if self.object_data(prototype).is_none() => intrinsic,
            _ => prototype,
        })
    }
}
