//! RegExp builtins: builtin layout.

use quench_rows::SlotIndex;

use super::*;
use quench_edge::ShapeId;

impl Vm {
    pub(super) fn regexp_builtin_receiver_matcher(
        &mut self,
        receiver: Value,
    ) -> Option<(Rc<quench_regexp::Regex>, RegExpFlags)> {
        let Some(Cell::RegExp { meta, .. }) = self.heap.get(receiver) else {
            return None;
        };
        let flags = meta.flags;
        let global = flags.contains(RegExpFlags::GLOBAL);
        // A non-global exec reads lastIndex through ToLength and updates it when sticky;
        // only a numeric lastIndex without stickiness leaves both unobservable.
        if !global && flags.contains(RegExpFlags::STICKY) {
            return None;
        }
        let (prototype, exec_slot) = self.regexp_builtin_layout_proof(receiver)?;
        let exec = self
            .heap
            .property_get(self.object_data(prototype)?, exec_slot.index())?;
        if !self.is_native_function(exec, Native::RegExpExec) {
            return None;
        }
        if !global {
            self.regexp_last_index_value(receiver)?.1.as_number()?;
        }
        let Some(Cell::RegExp { meta, .. }) = self.heap.get(receiver) else {
            return None;
        };
        let matcher = Self::regexp_matcher(&mut self.regexp.matchers, meta).ok()?;
        Some((matcher, flags))
    }

    /// The position in `symbol_layouts` of the newest proof of `symbol` for `realm`'s RegExp
    /// receivers of `receiver_shape` on `proto`, whose prototype keeps `prototype_shape` (the
    /// shapes `(receiver, prototype)`), or `None` when no recorded proof applies.
    pub(super) fn symbol_layout_position(
        &self,
        symbol: Value,
        realm: Value,
        proto: Value,
        (receiver_shape, prototype_shape): (ShapeId, ShapeId),
    ) -> Option<usize> {
        self.regexp.symbol_layouts.iter().rposition(|layout| {
            layout.method.symbol == symbol
                && layout.matches(realm, proto, receiver_shape)
                && layout.prototype == prototype_shape
        })
    }

    /// The method a recorded proof of `symbol` reads from `proto`, the prototype of `realm`'s
    /// RegExp, when the proof's shapes still hold: `Some` of that read, `None` when no recorded
    /// proof applies.
    fn recorded_symbol_method(
        &self,
        symbol: Value,
        realm: Value,
        proto: Value,
        receiver_shape: ShapeId,
    ) -> Option<Option<Value>> {
        let prototype_data = self.object_data(proto)?;
        let shapes = (receiver_shape, prototype_data.shape());
        let position = self.symbol_layout_position(symbol, realm, proto, shapes)?;
        let slot = self.regexp.symbol_layouts[position].slot;
        Some(self.heap.property_get(prototype_data, slot.index()))
    }

    /// `GetMethod(receiver, symbol)` for a RegExp `receiver` whose shape and prototype's
    /// shape prove the method an ordinary data property of `RegExp.prototype`
    /// (`RegExpLayout<SymbolMethod>`); `None` leaves the lookup to the general path.
    pub(in crate::vm) fn regexp_proven_symbol_method(
        &mut self,
        receiver: Value,
        symbol: Value,
    ) -> Option<Value> {
        if !matches!(self.heap.get(receiver), Some(Cell::RegExp { .. })) {
            return None;
        }
        let receiver_data = self.object_data(receiver)?;
        let (proto, receiver_shape) = (receiver_data.proto(), receiver_data.shape());
        let realm = self.realm.globals;
        // A recorded proof names its realm's prototype, so a match needs no intrinsics lookup.
        if let Some(method) = self.recorded_symbol_method(symbol, realm, proto, receiver_shape) {
            return method;
        }
        let prototype = self.regexp_record_in(realm)?.prototype;
        if proto != prototype {
            return None;
        }
        let prototype_shape = self.object_data(prototype)?.shape();
        let slot = self.verify_regexp_symbol_layout(receiver, prototype, symbol)?;
        self.remember_symbol_proof(
            realm,
            prototype,
            symbol,
            (receiver_shape, prototype_shape),
            slot,
        );
        self.heap.property_get(self.object_data(prototype)?, slot.index())
    }

    /// Records that `symbol` at `slot` of `prototype` is the method of `realm`'s receivers of
    /// `shapes` (receiver, prototype). A changed prototype shape invalidates every proof this
    /// realm made against the old one.
    fn remember_symbol_proof(
        &mut self,
        realm: Value,
        prototype: Value,
        symbol: Value,
        shapes: (ShapeId, ShapeId),
        slot: SlotIndex,
    ) {
        let (receiver_shape, prototype_shape) = shapes;
        self.regexp
            .symbol_layouts
            .retain(|layout| layout.realm != realm || layout.prototype == prototype_shape);
        remember_shape_proof(
            &mut self.regexp.symbol_layouts,
            REGEXP_SYMBOL_LAYOUTS * REGEXP_RECEIVER_SHAPES,
            RegExpLayout {
                realm,
                prototype_object: prototype,
                receiver: receiver_shape,
                prototype: prototype_shape,
                slot,
                method: SymbolMethod { symbol, steady: None },
            },
        );
    }

    /// Checks `regexp_proven_symbol_method`'s proof for the current shapes and returns the
    /// prototype's slot of `symbol`.
    #[cold]
    pub(super) fn verify_regexp_symbol_layout(
        &self,
        receiver: Value,
        prototype: Value,
        symbol: Value,
    ) -> Option<SlotIndex> {
        let key = PropertyKey::symbol(symbol);
        let shared = |object: Value| {
            self.object_data(object)
                .is_some_and(|data| !self.shape_is_dictionary(data.shape()))
        };
        if !shared(receiver)
            || !shared(prototype)
            || self.property_attributes(receiver, key).is_some()
        {
            return None;
        }
        if self.property_attributes(prototype, key)?.accessor {
            return None;
        }
        self.object_property_slot(prototype, key)
            .map(|(_, slot)| slot)
    }

    /// The shape-determined half of `regexp_builtin_receiver_matcher`'s proof for the RegExp
    /// `receiver`: its prototype is `RegExp.prototype`, neither shadows `exec`, `flags` or a
    /// flag accessor, and the prototype's accessors are the builtins. Returns the prototype
    /// and the slot of its `exec`, whose value the caller still reads.
    pub(super) fn regexp_builtin_layout_proof(
        &mut self,
        receiver: Value,
    ) -> Option<(Value, SlotIndex)> {
        let receiver_data = self.object_data(receiver)?;
        let (proto, receiver_shape) = (receiver_data.proto(), receiver_data.shape());
        let realm = self.realm.globals;
        // A recorded proof names its realm's prototype, so a match needs no intrinsics lookup.
        let proto_shape = self.object_data(proto).map(|data| data.shape());
        if let Some(layout) = self.regexp.builtin_layouts.iter().find(|layout| {
            layout.matches(realm, proto, receiver_shape)
                && Some(layout.prototype) == proto_shape
        }) {
            return Some((proto, layout.slot));
        }
        let prototype = self.regexp_record_in(realm)?.prototype;
        if proto != prototype {
            return None;
        }
        let prototype_shape = self.object_data(prototype)?.shape();
        let exec_slot = self.verify_regexp_builtin_layout(receiver, prototype)?;
        self.remember_builtin_layout(
            realm,
            prototype,
            (receiver_shape, prototype_shape),
            exec_slot,
        );
        Some((prototype, exec_slot))
    }

    /// Records the proof of `regexp_builtin_layout_proof` for `realm`'s prototype and the receiver
    /// and prototype shapes (receiver, prototype). A changed prototype shape invalidates every proof
    /// this realm made against the old one.
    fn remember_builtin_layout(
        &mut self,
        realm: Value,
        prototype: Value,
        shapes: (ShapeId, ShapeId),
        exec_slot: SlotIndex,
    ) {
        let (receiver_shape, prototype_shape) = shapes;
        self.regexp
            .builtin_layouts
            .retain(|layout| layout.realm != realm || layout.prototype == prototype_shape);
        remember_shape_proof(
            &mut self.regexp.builtin_layouts,
            REGEXP_RECEIVER_SHAPES,
            RegExpLayout {
                realm,
                prototype_object: prototype,
                receiver: receiver_shape,
                prototype: prototype_shape,
                slot: exec_slot,
                method: (),
            },
        );
    }

    /// Checks the shape-determined half of `regexp_builtin_receiver_matcher`'s proof and returns
    /// the slot of `RegExp.prototype.exec`.
    #[cold]
    pub(super) fn verify_regexp_builtin_layout(
        &mut self,
        receiver: Value,
        prototype: Value,
    ) -> Option<SlotIndex> {
        let RuntimeAtoms {
            regexp_exec: exec,
            regexp_flags: flags_atom,
            ..
        } = self.atom.runtime;
        if self
            .property_attributes(receiver, PropertyKey::string(exec))
            .is_some()
            || self
                .property_attributes(receiver, PropertyKey::string(flags_atom))
                .is_some()
            || self.regexp_last_index_slot(receiver).is_none()
            || !self.regexp_prototype_native_property(prototype, exec, Native::RegExpExec, false)
            || !self.regexp_prototype_native_property(
                prototype,
                flags_atom,
                Native::RegExpFlags,
                true,
            )
            || !self.regexp_flag_accessors_builtin(receiver, prototype)
        {
            return None;
        }
        self.object_property_slot(prototype, PropertyKey::string(exec))
            .map(|(_, slot)| slot)
    }

    /// Whether no flag accessor name is an own property of `receiver` and each is the builtin
    /// accessor of `prototype` (`REGEXP_FLAG_ACCESSORS`).
    fn regexp_flag_accessors_builtin(
        &mut self,
        receiver: Value,
        prototype: Value,
    ) -> bool {
        // This proof consumes the complete flag family in canonical order.
        let accessors = match self.atom.runtime.regexp_flag_accessors {
            Some(atoms) => atoms,
            None => {
                let atoms = std::array::from_fn(|i| self.intern_atom(REGEXP_FLAG_ACCESSORS[i].0));
                self.atom.runtime.regexp_flag_accessors = Some(atoms);
                atoms
            }
        };
        REGEXP_FLAG_ACCESSORS
            .iter()
            .zip(accessors)
            .all(|((_, native, _), atom)| {
                self.property_attributes(receiver, PropertyKey::string(atom))
                    .is_none()
                    && self.regexp_prototype_native_property(prototype, atom, *native, true)
            })
    }

    /// `regexp_builtin_exec_matcher`'s lookups past its proof, recording where they found
    /// `exec` while the prototype they read is a watched prototype, held on its layout, so a later
    /// change to it retires the proof.
    #[cold]
    #[inline(never)]
    pub(super) fn prove_regexp_exec(
        &self,
        intrinsics: &RegExpIntrinsics,
        shape: ShapeId,
    ) -> Option<SlotIndex> {
        let exec = PropertyKey::string(self.atom.runtime.regexp_exec);
        if self.property_shape_slot(shape, exec).is_some() {
            return None;
        }
        let prototype = self.object_data(intrinsics.prototype)?;
        let exec_slot = self.property_shape_slot(prototype.shape(), exec)?;
        if self.slot_attributes(prototype, exec_slot)?.accessor {
            return None;
        }
        // Allocating a RegExp marks its prototype, so the proof is recorded from the first; an
        // unwatched prototype's slot answers this call alone. The proof names the builtin exec
        // only while the RegExpExec fuse holds for the prototype, which the record subscribes to.
        let fuse_holds = self
            .heap
            .dependencies()
            .fuses()
            .intact(IntactFuse::RegExpExec, intrinsics.prototype)
            == Some(true);
        if fuse_holds {
            intrinsics.exec_proof.record(shape, exec_slot, |dependent| {
                self.watched_hold_chain(intrinsics.prototype, 1, dependent)
            });
        }
        Some(exec_slot)
    }

    /// The realm's recorded exec result layout (`RegExpResultTemplate`): the shape its
    /// arrays take and where each of `index`, `input` and `groups` sits.
    pub(super) fn regexp_result_layout(&self) -> Option<(ShapeId, RegExpResultSlots)> {
        let template = self.regexp_record()?.result_template?;
        let shape = self.object_data(template.anchor)?.shape();
        Some((shape, template.slots))
    }
}
