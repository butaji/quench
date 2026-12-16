//! `instanceof` against a constructor's `Symbol.hasInstance`: the holder cache, the native `@@hasInstance` check, and the ordinary `OrdinaryHasInstance` walk.

use crate::vm::cache_dependents::{ClearOnRetire, HeldCache, hold_values};
use quench_rows::SlotIndex;

use super::*;
use crate::code_dependencies::IntactFuse;
use quench_edge::ShapeId;

impl Vm {
    /// The slot of `constructor`'s own data `prototype` when it has no own `@@hasInstance`.
    pub(super) fn instanceof_constructor_slot(&mut self, constructor: Value) -> Option<SlotIndex> {
        let has_instance =
            PropertyKey::symbol(self.well_known_symbols.get(WellKnownSymbol::HasInstance)?);
        if self
            .property_attributes(constructor, has_instance)
            .is_some()
        {
            return None;
        }
        let prototype = PropertyKey::string(self.prototype_atom());
        if self.property_attributes(constructor, prototype)?.accessor {
            return None;
        }
        Some(self.object_property_slot(constructor, prototype)?.1)
    }

    /// Whether the `@@hasInstance` a constructor with prototype `holder` inherits is the
    /// native one held as data (`verify_has_instance_holder`): the first object on the chain
    /// with an own `@@hasInstance` holds it, and no proxy precedes it. A subclass constructor
    /// inherits it through its parent constructors.
    pub(super) fn inherits_native_has_instance(&mut self, holder: Value) -> bool {
        if self.remembers_inheriting_holder(holder) {
            return true;
        }
        let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::HasInstance) else {
            return false;
        };
        let mut current = holder;
        loop {
            if current == self.proof.instanceof_has_instance_holder {
                self.remember_inheriting_holder(holder);
                return true;
            }
            if matches!(self.heap.get(current), Some(Cell::Proxy { .. })) {
                return false;
            }
            if self
                .property_attributes(current, PropertyKey::symbol(symbol))
                .is_some()
            {
                return self.verify_has_instance_holder(current);
            }
            let Some(object) = self.heap.object(current) else {
                return false;
            };
            current = object.proto();
            if current.is_null() {
                return false;
            }
        }
    }

    /// Records that `holder` inherits the remembered native `@@hasInstance` holder, held on the
    /// links up to it, each marked a prototype first, so a change to any empties the record
    /// (`Vm::hold_chain`). The native holder's own `@@hasInstance` is read-only and
    /// non-configurable, so it is no link of the chain.
    pub(super) fn remember_inheriting_holder(&mut self, holder: Value) {
        let mut current = holder;
        let mut depth = 0u8;
        while current != self.proof.instanceof_has_instance_holder {
            let Some(object) = self.heap.object(current) else {
                return;
            };
            current = object.proto();
            let Some(deeper) = depth.checked_add(1) else {
                return;
            };
            depth = deeper;
        }
        let held = HeldCache::hold((), |dependent| {
            self.hold_inheriting_chain((holder, depth), dependent)
        });
        self.proof.instanceof_inheriting_holders[instanceof_holder_index(holder)] =
            held.map(|held| (holder, depth, held));
    }

    /// Whether `holder`'s `@@hasInstance` is the native `Function.prototype[@@hasInstance]` as a data
    /// property. The realm's `Function.prototype` is proved by the `FunctionHasInstance` fuse. Any other
    /// holder is proved by the method's identity: a read-only, non-configurable one is remembered for its
    /// lifetime, and a writable or configurable one is remembered as an own holder (`remember_own_holder`),
    /// until a write to the holder empties it. A live own-holder proof answers without a read.
    pub(super) fn verify_has_instance_holder(&mut self, holder: Value) -> bool {
        if self.remembers_own_holder(holder) {
            return true;
        }
        let Some(symbol) = self.well_known_symbols.get(WellKnownSymbol::HasInstance) else {
            return false;
        };
        let Some(attributes) = self.property_attributes(holder, PropertyKey::symbol(symbol)) else {
            return false;
        };
        let permanent = !attributes.writable && !attributes.configurable;
        let native = !attributes.accessor
            && if holder == self.proto.function {
                self.fuse_intact(IntactFuse::FunctionHasInstance)
            } else {
                self.symbol_property(holder, symbol).is_some_and(|method| {
                    matches!(
                        self.heap.function(method),
                        Some(record) if matches!(record.kind(), FunctionKind::Native(Native::FunctionPrototypeHasInstance))
                    )
                })
            };
        if native && permanent {
            self.set_instanceof_has_instance_holder(holder);
        } else if native && holder != self.proto.function {
            self.remember_own_holder(holder);
        }
        native
    }

    /// Records that `holder`'s own `@@hasInstance` is the native one while it is writable or configurable:
    /// `holder` is marked a prototype, so its value writes retire the record, and the record is held on the
    /// values of its exact shape (`hold_values`), so a layout change retires it too.
    fn remember_own_holder(&mut self, holder: Value) {
        self.mark_prototype(holder);
        let Some(shape) = self.heap.object(holder).map(|object| object.exact_shape()) else {
            return;
        };
        let held = HeldCache::hold((), |dependent| hold_values(dependent, shape));
        self.proof.instanceof_own_holders[instanceof_holder_index(holder)] =
            held.map(|held| (holder, held));
    }

    /// Whether `holder` holds a current proof that its own `@@hasInstance` is the native one
    /// (`Vm::instanceof_own_holders`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn remembers_own_holder(&self, holder: Value) -> bool {
        self.proof.instanceof_own_holders[instanceof_holder_index(holder)]
            .as_ref()
            .is_some_and(|(held, cache)| *held == holder && cache.is_held())
    }

    pub(in crate::vm) fn set_instanceof_has_instance_holder(&mut self, holder: Value) {
        self.proof.instanceof_has_instance_holder = holder;
        self.proof.instanceof_has_instance_link = ProtoLink::of(holder);
    }

    pub fn ordinary_has_instance(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        value: Value,
    ) -> Result<bool, JsError> {
        let _stack = self.enter_stack()?;
        self.with_call_roots([constructor, value], |vm| {
            if !vm.is_function(constructor) {
                return Ok(false);
            }
            let bound_env = match vm.heap.function(constructor) {
                Some(record)
                    if record.kind() == FunctionKind::Native(Native::FunctionBoundCall) =>
                {
                    Some(record.env)
                }
                _ => None,
            };
            if let Some(env) = bound_env {
                let target_atom = vm.atom.runtime.bound_target;
                let target = vm
                    .own_property(env, target_atom)
                    .unwrap_or(Value::UNDEFINED);
                return vm.instanceof(p, value, target);
            }
            if !vm.is_object_like(value) {
                return Ok(false);
            }
            let prototype_atom = vm.prototype_atom();
            let prototype = vm.get_property(p, constructor, prototype_atom)?;
            vm.require_object(p, prototype, Expected::InstanceofPrototypeIsNotAnObject)?;
            vm.with_call_roots([prototype], |vm| vm.prototype_on_chain(p, value, prototype))
        })
    }

    /// Whether `prototype` is on the chain above `value`: the `OrdinaryHasInstance` walk.
    fn prototype_on_chain(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        prototype: Value,
    ) -> Result<bool, JsError> {
        let current_root = self.heap.root(value);
        let result = self.walk_prototype_chain(p, current_root, prototype);
        self.heap.release_root(current_root);
        result
    }

    /// The walk of `prototype_on_chain`, one link per step from the value rooted at `current_root`.
    fn walk_prototype_chain(
        &mut self,
        p: &ResidualProgram,
        current_root: crate::heap::RootId,
        prototype: Value,
    ) -> Result<bool, JsError> {
        loop {
            let current = self
                .root_value(current_root)
                .expect("rooted instanceof traversal object");
            let next = self.object_get_prototype_of(p, current)?;
            self.heap.update_root(current_root, next);
            if next.is_null() {
                return Ok(false);
            }
            if next == prototype {
                return Ok(true);
            }
        }
    }

    /// `InstanceofOperator(value, constructor)` when it reduces to a prototype-chain walk:
    /// `constructor` is an unbound function without an own `@@hasInstance`, whose prototype
    /// holds the native `Function.prototype[@@hasInstance]` as data, whose own `prototype` is
    /// a data property holding an object, and `value`'s chain has no proxy. Every step is then
    /// an ordinary data read that runs no guest code and cannot throw; `None` leaves any other
    /// case, unobserved, to the general path.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn ordinary_instanceof(&mut self, value: Value, constructor: Value) -> Option<bool> {
        match self.steady_instanceof(value, constructor) {
            Some(holds) => Some(holds),
            None => self.ordinary_instanceof_walk(value, constructor),
        }
    }

    /// `ordinary_instanceof`'s steady case, which calls nothing: the remembered constructor
    /// layout and `@@hasInstance` holder, and a primitive or a value whose chain is object
    /// records up to the prototype or `null`. `None` leaves the rest to
    /// `ordinary_instanceof_walk`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn steady_instanceof(&self, value: Value, constructor: Value) -> Option<bool> {
        // A primitive is no instance, decided before `prototype` is read
        // (OrdinaryHasInstance step 3): a value outside the heap, or a string.
        if Self::primitive_instance(value, &self.heap) {
            self.steady_instanceof_target(constructor)?;
            return Some(false);
        }
        let target = self.steady_instanceof_target(constructor)?;
        self.instanceof_chain(value, target)
    }

    /// Whether `value` is a primitive for `instanceof`: outside the heap, or a string.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn primitive_instance(value: Value, heap: &crate::heap::Heap) -> bool {
        value.direct_object_index().is_none()
            && (value.heap_index().is_none() || heap.is_string(value))
    }

    /// The encoded link of `constructor`'s `prototype` object where the steady case holds:
    /// the remembered constructor layout, the native `@@hasInstance` inherited, and a
    /// `prototype` that is an object record.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn steady_instanceof_target(&self, constructor: Value) -> Option<ProtoLink> {
        self.proved_constructor(constructor)
            .map(|(_, link, _)| link)
    }

    /// The link of `constructor`'s `prototype` that a held instanceof proof names, while the proof
    /// stands (`Vm::proved_instanceof`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn instanceof_target(&self, constructor: Value) -> Option<ProtoLink> {
        self.proof.instanceof[instanceof_holder_index(constructor)]
            .as_ref()
            .filter(|(held, _)| *held == constructor)
            .and_then(|(_, cache)| cache.with(|target| *target))
    }

    /// `proved_instanceof` under a current proof of a primitive (`false`, as there) or a direct
    /// object whose chain is all object records: `None` for anything else (no proof, another
    /// heap value, a link outside the records), which `proved_instanceof` decides. Calls
    /// nothing, so a handler's hit path builds no frame.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn record_instanceof(&self, value: Value, constructor: Value) -> Option<bool> {
        let target = self.instanceof_target(constructor)?;
        let Some(record) = value.direct_object_index() else {
            return (!value.is_heap() || value.direct_string_index().is_some()).then_some(false);
        };
        let mut object = self.heap.object_record_by_id(record);
        loop {
            let link = object.proto_link();
            if link == target {
                return Some(true);
            }
            if link == ProtoLink::NULL {
                return Some(false);
            }
            object = self.heap.object_record_by_id(link.object_record_id()?);
        }
    }

    /// `steady_instanceof` through the proof `constructor` holds (`Vm::instanceof_proofs`):
    /// its `prototype` link, read once and kept while no slot or layout of the constructor
    /// (marked a prototype) changes, nor the chain it inherits `@@hasInstance` through, so a
    /// use reads neither its layout nor its `prototype`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn proved_instanceof(&mut self, value: Value, constructor: Value) -> Option<bool> {
        let Some(target) = self.instanceof_target(constructor) else {
            return self.prove_instanceof(value, constructor);
        };
        if Self::primitive_instance(value, &self.heap) {
            return Some(false);
        }
        self.instanceof_chain(value, target)
    }

    /// `proved_instanceof` without a current proof: the steady case, which then records one.
    #[inline(never)]
    fn prove_instanceof(&mut self, value: Value, constructor: Value) -> Option<bool> {
        let holds = self.steady_instanceof(value, constructor)?;
        if let Some(target) = self.steady_instanceof_target(constructor)
            && let Some((shape, link)) = self
                .heap
                .function(constructor)
                .map(|function| (function.object.exact_shape(), function.object.proto_link()))
            && let Some(chain) = self.inheriting_chain(link)
        {
            self.heap.mark_prototype(constructor);
            // The mark may have changed the exact shape the subscription names.
            let shape = self
                .heap
                .function(constructor)
                .map_or(shape, |function| function.object.exact_shape());
            // The constructor's own values and layout empty the proof, and so does the chain it
            // inherits `@@hasInstance` through. Another prototype's change leaves it standing.
            let held = HeldCache::hold(target, |dependent| {
                hold_values(dependent, shape) && self.hold_inheriting_chain(chain, dependent)
            });
            self.proof.instanceof[instanceof_holder_index(constructor)] =
                held.map(|held| (constructor, held));
        }
        Some(holds)
    }

    /// The chain under which a constructor whose prototype `link` names inherits the native
    /// `@@hasInstance`, as its holder and depth: of no links where the link is the native holder's
    /// (depth 0), else the remembered holder's (`remember_inheriting_holder`), where it still holds.
    fn inheriting_chain(&self, link: ProtoLink) -> Option<(Value, u8)> {
        if link == self.proof.instanceof_has_instance_link {
            return Some((Value::NULL, 0));
        }
        let holder = link.prototype();
        self.proof.instanceof_inheriting_holders[instanceof_holder_index(holder)]
            .as_ref()
            .filter(|(held, _, cache)| *held == holder && cache.is_held())
            .map(|(_, depth, _)| (holder, *depth))
    }

    /// Holds `dependent` on the chain `(holder, depth)` of `inheriting_chain`: the links from
    /// `holder` up to the native holder (`hold_chain`). Depth 0 names no link, so the hold is on
    /// the layouts of any prototype, which the events that reset every prototype's dependents
    /// empty. `false` where the reader table is full.
    fn hold_inheriting_chain(&mut self, (holder, depth): (Value, u8), dependent: &std::rc::Rc<ClearOnRetire>) -> bool {
        if depth == 0 {
            let code: std::rc::Rc<dyn crate::code_dependencies::DependentCode> = dependent.clone();
            return crate::code_dependencies::subscribe_stamps(&[crate::heap::record_prototype_layouts()], &code);
        }
        self.hold_chain(holder, depth, dependent)
    }

    /// `ordinary_instanceof` in full: whatever its steady case leaves.
    #[inline(never)]
    fn ordinary_instanceof_walk(&mut self, value: Value, constructor: Value) -> Option<bool> {
        let record = self.heap.function(constructor)?;
        let object = &record.object;
        if record.kind() == FunctionKind::Native(Native::FunctionBoundCall) {
            return None;
        }
        let (shape, holder) = (object.shape(), object.proto());
        let prototype = self.instanceof_prototype(constructor, shape)?;
        if !self.inherits_native_has_instance(holder) {
            return None;
        }
        if !self.is_object_like(value) {
            return Some(false);
        }
        if !self.is_object_like(prototype) {
            return None;
        }
        self.instanceof_chain_walk(value, prototype)
    }

    /// The `prototype` value of `constructor`, of layout `shape`: read at the slot the layout memo
    /// names where the memo holds for `shape`, else at the slot found now and remembered unless
    /// `shape` is a dictionary's.
    fn instanceof_prototype(&mut self, constructor: Value, shape: ShapeId) -> Option<Value> {
        let remembered = self.proof.instanceof_constructor_layouts[instanceof_layout_index(shape)]
            .filter(|(cached, _)| *cached == shape)
            .map(|(_, slot)| slot);
        let slot = match remembered {
            Some(slot) => slot,
            None => {
                let slot = self.instanceof_constructor_slot(constructor)?;
                if !self.shape_is_dictionary(shape) {
                    self.proof.instanceof_constructor_layouts[instanceof_layout_index(shape)] =
                        Some((shape, slot));
                }
                slot
            }
        };
        self.heap.property_get(self.object_data(constructor)?, slot.index())
    }

    /// Whether the object chain of `value` reaches `prototype`, one cell lookup per link: a proxy
    /// anywhere on the chain needs the full algorithm.
    fn instanceof_chain_walk(&self, value: Value, prototype: Value) -> Option<bool> {
        let mut current = value;
        loop {
            let next = match self.heap.object_record(current) {
                Some(object) => object.proto(),
                None => match self.heap.get(current) {
                    Some(Cell::Proxy { .. }) => return None,
                    _ => self
                        .heap
                        .object(current)
                        .map_or(Value::NULL, |object| object.proto()),
                },
            };
            if next.is_null() {
                return Some(false);
            }
            if next == prototype {
                return Some(true);
            }
            current = next;
        }
    }

    /// `left instanceof right` when it reduces to a prototype-chain walk; `None` for any
    /// other operator or a case the full algorithm must decide.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn instanceof_truthy(&mut self, op: u32, left: Value, right: Value) -> Option<bool> {
        if op != oxc_ast::ast::BinaryOperator::Instanceof as u32 {
            return None;
        }
        self.ordinary_instanceof(left, right)
    }

    /// Whether `holder` holds a current proof that it inherits the native `@@hasInstance`
    /// (`Vm::instanceof_inheriting_holders`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn remembers_inheriting_holder(&self, holder: Value) -> bool {
        self.proof.instanceof_inheriting_holders[instanceof_holder_index(holder)]
            .as_ref()
            .is_some_and(|(held, _, cache)| *held == holder && cache.is_held())
    }
}
