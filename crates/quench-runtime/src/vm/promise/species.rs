//! Promise species: the constructor a reaction derives, its proof, and `Promise.resolve` for a constructor.

use super::*;

impl Vm {
    /// Whether `promise`'s species steps provably answer the intrinsic `%Promise%`: its
    /// `constructor` reads as plain data (`plain_named_load`) to that constructor — or to
    /// `undefined`, which PromiseSpeciesConstructor answers with the intrinsic — and the
    /// constructor's own `@@species` is still an intrinsic accessor, whose getter returns
    /// its receiver (`has_intrinsic_species_getter`). Both reads observe nothing, so a
    /// failed proof only leaves the observable steps to the general path.
    pub(in crate::vm) fn promise_species_intrinsic(&mut self, promise: Value) -> bool {
        if self.promise_species_proved(promise) {
            return true;
        }
        let constructor_atom = self.runtime_atoms.constructor;
        let Some(constructor) = self.plain_named_load(promise, constructor_atom) else {
            return false;
        };
        if constructor.is_undefined() {
            return true;
        }
        let intrinsic = constructor == self.intrinsic_promise_constructor()
            && self.has_intrinsic_species_getter(constructor);
        if intrinsic {
            self.record_promise_species_proof(promise, constructor);
        }
        intrinsic
    }

    /// Whether the `PromiseSpeciesProof` answers `promise`: a receiver of the proved layout
    /// (shape and prototype), with no side descriptors, under the epoch and cells the proof was
    /// made in.
    #[inline]  // AUDIT(TOD-2538 #54) open work order (do it, then delete this comment; never delete it unfixed): drop the per-use intrinsic_epoch compare; subscribe the species proof via code_dependencies and remove its census_metrics allowlist entry.
    pub(in crate::vm) fn promise_species_proved(&self, promise: Value) -> bool {
        let proofs = self.promise_species_proof.borrow();
        let Some(proof) = proofs.as_ref() else {
            return false;
        };
        let Some(data) = self.heap.ordinary_object(promise) else {
            return false;
        };
        data.layout_id() == proof.layout
            && proof.intrinsic_epoch == crate::heap::intrinsic_epoch()
            && proof.cells.iter().all(|cell| cell.holds())
            && !data.has_side_descriptors()
            && proof.realm == self.realm.globals
    }

    /// Records the `PromiseSpeciesProof` of `promise`, whose `constructor` read found the
    /// realm's `%Promise%` with its intrinsic `@@species` getter, where the read's proof found
    /// the constructor inherited from a prototype: the holder and the constructor become
    /// watched prototypes, whose writes retire the proof.
    pub(in crate::vm) fn record_promise_species_proof(
        &mut self,
        promise: Value,
        constructor: Value,
    ) {
        use super::symbol_load_proof::SymbolLoadAnswer;
        let Some(data) = self.heap.ordinary_object(promise) else {
            return;
        };
        let (layout, key, prototype) = (
            data.layout_id(),
            PropertyKey::string(self.runtime_atoms.constructor),
            data.proto(),
        );
        let Some(SymbolLoadAnswer::Inherited { hops, .. }) =
            self.symbol_load_proofs.answer(data.layout_id(), key)
        else {
            return;
        };
        // The holder is `hops` links up from the promise.
        let mut holder = promise;
        for _ in 0..hops {
            let Some(link) = self.heap.object(holder) else {
                return;
            };
            holder = link.proto();
        }
        let (Some(chain), Some(own)) = (
            self.chain_cell(prototype, hops),
            self.chain_cell(constructor, 1),
        ) else {
            *self.promise_species_proof.borrow_mut() = None;
            return;
        };
        let watch = |object| {
            self.heap
                .object(object)
                .and_then(|data| crate::heap::watch_prototype_values(data.exact_shape()))
        };
        *self.promise_species_proof.borrow_mut() =
            watch(holder)
                .zip(watch(constructor))
                .map(|(holder, constructor)| PromiseSpeciesProof {
                    layout,
                    intrinsic_epoch: crate::heap::intrinsic_epoch(),
                    cells: [chain, own],
                    realm: self.realm.globals,
                    _watches: [holder, constructor],
                });
    }

    /// The active realm's `%Promise%`, which its field follows (`Vm::note_realm_promise`)
    /// without hashing the intrinsics table.
    pub(in crate::vm) fn intrinsic_promise_constructor(&self) -> Value {
        debug_assert_eq!(
            self.realm
                .intrinsics
                .promise_constructors
                .get(&self.realm.globals)
                .copied(),
            Some(self.promise_constructor)
        );
        self.promise_constructor
    }

    pub(in crate::vm) fn promise_species_constructor(
        &mut self,
        p: &ResidualProgram,
        promise: Value,
    ) -> Result<Value, JsError> {
        // A read that runs no guest code and finds the intrinsic species answers at once.
        if self.promise_species_intrinsic(promise) {
            return Ok(self.intrinsic_promise_constructor());
        }
        let constructor_atom = self.runtime_atoms.constructor;
        let constructor = self.get_property(p, promise, constructor_atom)?;
        if constructor.is_undefined() {
            return Ok(self.intrinsic_promise_constructor());
        }
        if !self.is_object_like(constructor) {
            return Err(self.type_error(p, "Promise constructor is not an object".into()));
        }
        let species = self.species_of(p, constructor)?;
        if species.is_undefined() || species.is_null() {
            Ok(self.intrinsic_promise_constructor())
        } else if self.is_constructable(species) {
            Ok(species)
        } else {
            Err(self.type_error(p, "Promise species is not a constructor".into()))
        }
    }

    /// Resolves a fresh %Promise% to the value `value` roots, for `Promise.resolve` on the
    /// intrinsic constructor, and returns it.
    fn resolve_fresh_promise(
        &mut self,
        p: &ResidualProgram,
        value: RootId,
    ) -> Result<Value, JsError> {
        let promise = self.promise_object()?;
        let value = self.heap.root_value(value).unwrap();
        self.with_call_roots([promise], |vm| vm.promise_resolve_value(p, promise, value))?;
        Ok(promise)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn promise_resolve_for_constructor(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        value: Value,
    ) -> Result<Value, JsError> {
        // A promise whose `constructor` read runs no guest code and names `constructor` is
        // itself, as the [[Get]] below would find.
        if self.is_promise(value) && self.promise_constructor_data(value) == Some(constructor) {
            return Ok(value);
        }
        let constructor = self.heap.root(constructor);
        let value = self.heap.root(value);
        let outcome = (|| {
            let input = self.heap.root_value(value).unwrap();
            if self.is_promise(input) {
                let constructor_atom = self.runtime_atoms.constructor;
                let observed = self.get_property(p, input, constructor_atom)?;
                if observed == self.heap.root_value(constructor).unwrap() {
                    return Ok(self.heap.root_value(value).unwrap());
                }
            }
            let constructor = self.heap.root_value(constructor).unwrap();
            if constructor == self.intrinsic_promise_constructor() {
                // NewPromiseCapability(%Promise%) observes nothing: the executor is internal
                // and %Promise%.prototype is fixed, so resolve a fresh promise directly
                // instead of through resolving functions no code can reach.
                return self.resolve_fresh_promise(p, value);
            }
            let (promise, resolve, _) = self.new_promise_capability(p, constructor)?;
            let value = self.heap.root_value(value).unwrap();
            self.call_value(p, resolve, Value::UNDEFINED, &[value])?;
            Ok(promise)
        })();
        self.heap.release_root(constructor);
        self.heap.release_root(value);
        outcome
    }

    /// `promise.constructor` where its read runs no guest code: absent from the promise's own
    /// shape, which answers for it (`shape_property_lookup`), and a data property of its
    /// prototype's. A getter reads as `undefined` here (`slot_data_value`), which names no
    /// constructor. `None` leaves the read to [[Get]].
    fn promise_constructor_data(&self, promise: Value) -> Option<Value> {
        let atom = self.runtime_atoms.constructor;
        let own = self.shape_property_lookup(promise, atom)?;
        if self.shape_slot(own.shape(), atom).is_some() {
            return None;
        }
        let holder = self.shape_property_lookup(own.proto(), atom)?;
        let slot = self.shape_slot(holder.shape(), atom)?;
        self.slot_data_value(holder, slot)
    }
}
