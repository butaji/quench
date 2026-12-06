//! `instanceof` against a constructor's `Symbol.hasInstance`: the holder cache, the native `@@hasInstance` check, and the ordinary `OrdinaryHasInstance` walk.

use super::*;

impl Vm {
    /// The slot of `constructor`'s own data `prototype` when it has no own `@@hasInstance`.
    pub(super) fn instanceof_constructor_slot(&mut self, constructor: Value) -> Option<usize> {
        let has_instance = PropertyKey::symbol(
            self.atom_state
                .well_known_symbols
                .get(WellKnownSymbol::HasInstance)?,
        );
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

    /// Whether `holder`'s `@@hasInstance` is the native `Function.prototype[@@hasInstance]`
    /// as a data property; remembers a holder whose property can never change.
    /// Whether the `@@hasInstance` a constructor with prototype `holder` inherits is the
    /// native one held as data (`verify_has_instance_holder`): the first object on the chain
    /// with an own `@@hasInstance` holds it, and no proxy precedes it. A subclass constructor
    /// inherits it through its parent constructors.
    pub(super) fn inherits_native_has_instance(&mut self, holder: Value) -> bool {
        if self.remembers_inheriting_holder(holder) {
            return true;
        }
        let Some(symbol) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::HasInstance)
        else {
            return false;
        };
        let mut current = holder;
        loop {
            if current == self.shape_proofs.instanceof_has_instance_holder {
                self.remember_inheriting_holder(holder);
                return true;
            }
            if matches!(self.core.heap.get(current), Some(Cell::Proxy { .. })) {
                return false;
            }
            if self
                .property_attributes(current, PropertyKey::symbol(symbol))
                .is_some()
            {
                return self.verify_has_instance_holder(current);
            }
            let Some(object) = self.core.heap.object(current) else {
                return false;
            };
            current = object.proto();
            if current.is_null() {
                return false;
            }
        }
    }

    /// Records that `holder` inherits the remembered native `@@hasInstance` holder, under the
    /// cell of the links up to it, each marked a prototype first, so a change to any retires
    /// the record (`Vm::chain_cell`). The native holder's own `@@hasInstance` is read-only and
    /// non-configurable, so it is no link of the cell.
    pub(super) fn remember_inheriting_holder(&mut self, holder: Value) {
        let mut current = holder;
        let mut depth = 0u8;
        while current != self.shape_proofs.instanceof_has_instance_holder {
            let Some(object) = self.core.heap.object(current) else {
                return;
            };
            current = object.proto();
            let Some(deeper) = depth.checked_add(1) else {
                return;
            };
            depth = deeper;
        }
        if let Some(cell) = self.chain_cell(holder, depth) {
            self.shape_proofs.instanceof_inheriting_holders[instanceof_holder_index(holder)] =
                Some((holder, cell));
        }
    }

    pub(super) fn verify_has_instance_holder(&mut self, holder: Value) -> bool {
        let Some(symbol) = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::HasInstance)
        else {
            return false;
        };
        let Some(attributes) = self.property_attributes(holder, PropertyKey::symbol(symbol)) else {
            return false;
        };
        let native = !attributes.accessor
            && self.symbol_property(holder, symbol).is_some_and(|method| {
                matches!(
                    self.core.heap.function(method),
                    Some(FunctionRecord {
                        kind: FunctionKind::Native(Native::FunctionPrototypeHasInstance),
                        ..
                    })
                )
            });
        if native && !attributes.writable && !attributes.configurable {
            self.set_instanceof_has_instance_holder(holder);
        }
        native
    }

    pub(in crate::vm) fn set_instanceof_has_instance_holder(&mut self, holder: Value) {
        self.shape_proofs.instanceof_has_instance_holder = holder;
        self.shape_proofs.instanceof_has_instance_link = ProtoLink::of(holder);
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
            let bound_env = match vm.core.heap.function(constructor) {
                Some(FunctionRecord {
                    kind: FunctionKind::Native(Native::FunctionBoundCall),
                    env,
                    ..
                }) => Some(*env),
                _ => None,
            };
            if let Some(env) = bound_env {
                let target_atom = vm.atom_state.runtime_atoms.bound_target;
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
            if !vm.is_object_like(prototype) {
                return Err(vm.type_error(p, "instanceof prototype is not an object".into()));
            }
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
        let current_root = self.core.heap.root(value);
        let result = self.walk_prototype_chain(p, current_root, prototype);
        self.core.heap.release_root(current_root);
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
            self.core.heap.update_root(current_root, next);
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
    #[inline(always)]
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
    #[inline(always)]
    pub fn steady_instanceof(&self, value: Value, constructor: Value) -> Option<bool> {
        // A primitive is no instance, decided before `prototype` is read
        // (OrdinaryHasInstance step 3): a value outside the heap, or a string.
        if Self::primitive_instance(value, &self.core.heap) {
            self.steady_instanceof_target(constructor)?;
            return Some(false);
        }
        let target = self.steady_instanceof_target(constructor)?;
        self.instanceof_chain(value, target)
    }

    /// Whether `value` is a primitive for `instanceof`: outside the heap, or a string.
    #[inline(always)]
    fn primitive_instance(value: Value, heap: &crate::heap::Heap) -> bool {
        value.direct_object_index().is_none()
            && (value.heap_index().is_none() || heap.is_string(value))
    }

    /// The encoded link of `constructor`'s `prototype` object where the steady case holds:
    /// the remembered constructor layout, the native `@@hasInstance` inherited, and a
    /// `prototype` that is an object record.
    #[inline(always)]
    fn steady_instanceof_target(&self, constructor: Value) -> Option<ProtoLink> {
        let FunctionRecord { kind, object, .. } = self.core.heap.function(constructor)?;
        if matches!(kind, FunctionKind::Native(Native::FunctionBoundCall)) {
            return None;
        }
        let (shape, slot) = self.shape_proofs.instanceof_constructor_layouts
            [instanceof_layout_index(object.shape())]?;
        if shape != object.shape()
            || object.proto_link() != self.shape_proofs.instanceof_has_instance_link
                && !self.remembers_inheriting_holder(object.proto())
        {
            return None;
        }
        // SAFETY: the memo names the slot of `prototype` in the shape it holds, which is
        // never a dictionary's, so the slot exists.
        let prototype = unsafe { self.core.heap.property_get_shaped(object, slot) }?;
        if prototype.is_deleted() {
            return None;
        }
        ProtoLink::object_record(prototype.direct_object_index()?)
    }

    /// `proved_instanceof` under a current proof of a primitive (`false`, as there) or a direct
    /// object whose chain is all object records: `None` for anything else (no proof, another
    /// heap value, a link outside the records), which `proved_instanceof` decides. Calls
    /// nothing, so a handler's hit path builds no frame.
    #[inline(always)]
    pub fn record_instanceof(&self, value: Value, constructor: Value) -> Option<bool> {
        let proof = &self.shape_proofs.instanceof_proofs[instanceof_holder_index(constructor)];
        if proof.0 != constructor
            || !proof
                .2
                .as_ref()
                .is_some_and(|(watch, cell)| watch.is_published() && cell.holds())
        {
            return None;
        }
        let target = proof.1;
        let Some(record) = value.direct_object_index() else {
            return (!value.is_heap() || value.direct_string_index().is_some()).then_some(false);
        };
        let mut object = self.core.heap.object_record_by_id(record);
        loop {
            let link = object.proto_link();
            if link == target {
                return Some(true);
            }
            if link == ProtoLink::NULL {
                return Some(false);
            }
            object = self.core.heap.object_record_by_id(link.object_record_id()?);
        }
    }

    /// `steady_instanceof` through the proof `constructor` holds (`Vm::instanceof_proofs`):
    /// its `prototype` link, read once and kept while no slot or layout of the constructor
    /// (marked a prototype) changes, nor the chain it inherits `@@hasInstance` through, so a
    /// use reads neither its layout nor its `prototype`.
    #[inline(always)]
    pub fn proved_instanceof(&mut self, value: Value, constructor: Value) -> Option<bool> {
        let proof = &self.shape_proofs.instanceof_proofs[instanceof_holder_index(constructor)];
        if proof.0 != constructor
            || !proof
                .2
                .as_ref()
                .is_some_and(|(watch, cell)| watch.is_published() && cell.holds())
        {
            return self.prove_instanceof(value, constructor);
        }
        let target = proof.1;
        if Self::primitive_instance(value, &self.core.heap) {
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
            && let Some(chain) = self.inheriting_cell(link)
        {
            self.core.heap.mark_prototype(constructor);
            let watch = crate::code_dependencies::new_dependency();
            let code: std::rc::Rc<dyn crate::code_dependencies::DependentCode> = watch.clone();
            // The mark may have changed the exact shape the subscription names.
            let shape = self
                .heap
                .function(constructor)
                .map_or(shape, |function| function.object.exact_shape());
            // The constructor's own values and layout retire the watch; the chain it inherits
            // `@@hasInstance` through retires the cell. Another prototype's change leaves both.
            if crate::heap::hold_prototype_values(shape, &code) {
                self.shape_proofs.instanceof_proofs[instanceof_holder_index(constructor)] =
                    (constructor, target, Some((watch, chain)));
            }
        }
        Some(holds)
    }

    /// The cell under which a constructor whose prototype `link` names inherits the native
    /// `@@hasInstance`: of no chain where the link is the native holder's, else the remembered
    /// holder's (`remember_inheriting_holder`), where it still holds.
    fn inheriting_cell(&mut self, link: ProtoLink) -> Option<crate::heap::ChainCell> {
        if link == self.shape_proofs.instanceof_has_instance_link {
            return self.chain_cell(Value::NULL, 0);
        }
        let holder = link.prototype();
        self.shape_proofs.instanceof_inheriting_holders[instanceof_holder_index(holder)]
            .filter(|(held, cell)| *held == holder && cell.holds())
            .map(|(_, cell)| cell)
    }

    /// `ordinary_instanceof` in full: whatever its steady case leaves.
    #[inline(never)]
    fn ordinary_instanceof_walk(&mut self, value: Value, constructor: Value) -> Option<bool> {
        let FunctionRecord { kind, object, .. } = self.core.heap.function(constructor)?;
        if matches!(kind, FunctionKind::Native(Native::FunctionBoundCall)) {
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
    fn instanceof_prototype(&mut self, constructor: Value, shape: u32) -> Option<Value> {
        let remembered = self.shape_proofs.instanceof_constructor_layouts
            [instanceof_layout_index(shape)]
        .filter(|(cached, _)| *cached == shape)
        .map(|(_, slot)| slot);
        let slot = match remembered {
            Some(slot) => slot,
            None => {
                let slot = self.instanceof_constructor_slot(constructor)?;
                if !self.shape_is_dictionary(shape) {
                    self.shape_proofs.instanceof_constructor_layouts
                        [instanceof_layout_index(shape)] = Some((shape, slot));
                }
                slot
            }
        };
        self.core
            .heap
            .property_get(self.object_data(constructor)?, slot)
    }

    /// Whether the object chain of `value` reaches `prototype`, one cell lookup per link: a proxy
    /// anywhere on the chain needs the full algorithm.
    fn instanceof_chain_walk(&self, value: Value, prototype: Value) -> Option<bool> {
        let mut current = value;
        loop {
            let next = match self.core.heap.object_record(current) {
                Some(object) => object.proto(),
                None => match self.core.heap.get(current) {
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
    #[inline(always)]
    pub fn instanceof_truthy(&mut self, op: u32, left: Value, right: Value) -> Option<bool> {
        if op != oxc_ast::ast::BinaryOperator::Instanceof as u32 {
            return None;
        }
        self.ordinary_instanceof(left, right)
    }

    /// Whether `holder` holds a current proof that it inherits the native `@@hasInstance`
    /// (`Vm::instanceof_inheriting_holders`).
    #[inline(always)]
    pub(in crate::vm) fn remembers_inheriting_holder(&self, holder: Value) -> bool {
        self.shape_proofs.instanceof_inheriting_holders[instanceof_holder_index(holder)]
            .is_some_and(|(held, cell)| held == holder && cell.holds())
    }
}
