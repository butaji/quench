//! The element rows of a base the record observed as one typed array kind (`typed_only`), and the typed arms of a base
//! whose kind is open (`row_or_typed`): each row over the kind's view that the base's record proves, leaving where it
//! proves none.

use super::*;

impl Lowering<'_, '_> {
    /// The element `row` of a base whose record observed the typed array kind `native` alone: the row over that kind's
    /// view, which an earlier access of the same base and kind proved (`Proofs::typed`) or this one proves and keeps. Any
    /// other base, a direct array included, leaves at `exit` before the row's effect: no VM store runs, so no backing
    /// moves and the kept views stay current past a store.
    pub(super) fn typed_only(
        &mut self,
        state: &mut State,
        (base, bits, native): (
            Register,
            ir::Value,
            quench_runtime::staged::typed_elements::NativeKind,
        ),
        (row, destination, exit): (Operation<ir::Value, EmitProof>, Option<Register>, ir::Block),
    ) -> Option<ir::Value> {
        let view = self.typed_view_kept(state, (base, bits, native), destination.is_none(), exit);
        let held = self
            .flow
            .held_view
            .replace(frame_elements::Held::TypedValues(view));
        let value = self.step(state, frame::Edges::ValueGuarded { miss: exit }, row);
        self.flow.held_view = held;
        match (value, destination) {
            (Step::Value(value), Some(_)) => Some(value),
            _ => None,
        }
    }

    /// Keeps the proof of `view` for every register that holds the same word `bits` as `base`, in place of their prior proofs.
    fn keep_typed_proofs(
        state: &mut State,
        (base, bits): (Register, ir::Value),
        native: quench_runtime::staged::typed_elements::NativeKind,
        view: &TypedView<ir::Value>,
        writable: bool,
    ) {
        // Every register holding the same word (a copy of the base) holds the same view.
        let same: smallvec::SmallVec<[Register; 4]> = (0..state.values.len())
            .filter(|&register| {
                register == usize::from(base)
                    || state.values[register].tagged == super::TaggedView::Value(bits)
            })
            .map(|register| register as Register)
            .collect();
        state
            .proofs
            .typed
            .retain(|proof| !same.contains(&proof.register));
        for register in same {
            state.proofs.typed.push(super::TypedProof {
                register,
                kind: native.kind,
                values: view.values,
                length: view.length,
                writable,
                kept: false,
            });
        }
    }

    /// The view of the typed array `bits` of kind `native` an earlier access proved and no storage change retired
    /// (`Proofs::typed`), else proved here, leaving at `exit`, and kept for the accesses after.
    pub(super) fn typed_view_kept(
        &mut self,
        state: &mut State,
        (base, bits, native): (
            Register,
            ir::Value,
            quench_runtime::staged::typed_elements::NativeKind,
        ),
        writable: bool,
        exit: ir::Block,
    ) -> TypedView<ir::Value> {
        if let Some(proof) = self.typed_view_of(state, (base, native.kind, writable), exit) {
            return TypedView {
                values: proof.values,
                length: proof.length,
                kind: quench_runtime::staged::typed_elements::ViewKind::Static(native),
                within: false,
            };
        }
        // A unit that also stores into a typed array proves its views for stores at once: one proof serves both.
        let publish = !writable;
        let writable = writable || self.typed_stores();
        let view = self.typed_view_here((bits, Some(native)), writable, exit, publish);
        Self::keep_typed_proofs(state, (base, bits), native, &view, writable);
        view
    }

    /// Whether the unit holds a typed-only element store (`typed_only_at`).
    // HAND-WRITTEN [Operation ElementWrite]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn typed_stores(&self) -> bool {
        // A store's base is often another register holding the same array (a copy the reads do not name): any
        // typed-only store of the unit proves the reads' views for stores too, as one proof serves both.
        self.inputs
            .unit
            .instructions
            .iter()
            .enumerate()
            .any(|(pc, instruction)| {
                self.typed_only_at(pc)
                    && matches!(
                        crate::compiled::performed(*instruction),
                        Some(Operation::ElementWrite { .. })
                    )
            })
    }

    /// An element read at `pc` of a base no loop array holds, whose record observed one native typed array kind
    /// (`typed_only_at`), over the kept view (`typed_view_kept`): an int32 kind's element as its int32 word
    /// (`typed_read_integer`), any other's as its Number in a float register, with no Number word made and tested
    /// again. `false` where the read is not one, with nothing emitted.
    // HAND-WRITTEN [Operation ElementRead]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn typed_int_read(
        &mut self,
        state: &mut State,
        pc: usize,
        (destination, base, key): (Register, Register, quench_runtime::bytecode::Operand),
        exit: ir::Block,
    ) -> bool {
        let Some(native) = self
            .inputs
            .observed
            .kind_at(pc)
            .and_then(quench_runtime::staged::typed_elements::NativeKind::new)
        else {
            return false;
        };
        let bits = self.tagged(state, base);
        if !native.is_int32() {
            // Any other native kind's element is read as the Number it is, into a float register (`typed_read`):
            // no Number word is boxed and tested again.
            let view = self.typed_view_kept(state, (base, bits, native), false, exit);
            let held = self
                .flow
                .held_view
                .replace(frame_elements::Held::Typed(view));
            let read = self.step(
                state,
                frame::Edges::ValueGuarded { miss: exit },
                Operation::ElementRead {
                    base,
                    key,
                    destination,
                },
            );
            self.flow.held_view = held;
            let Step::Value(number) = read else {
                unreachable!("an element read yields a value or leaves at its miss edge")
            };
            self.set_number(state, destination, number);
            return true;
        }
        let Some(index) = self.operand_index(state, key, exit) else {
            return false;
        };
        let view = self.typed_view_kept(state, (base, bits, native), false, exit);
        let word = {
            let mut stage = super::super::object_slots::emit(&mut self.builder);
            let index = stage.uextend32(index);
            typed_read_integer(&mut stage, view, index, exit)
        }
        .expect("an int32 kind's static view reads its integer");
        let int = if self.raw_lane(word) == Lane::I64 {
            self.raw_unary(Unary::Narrow(Lane::I32), word)
        } else {
            word
        };
        self.set_int(state, destination, int);
        true
    }

    /// Whether the element access at `pc` takes `typed_only`: its record observed one native typed array kind.
    pub(in super::super) fn typed_only_at(&self, pc: usize) -> bool {
        self.inputs
            .observed
            .kind_at(pc)
            .and_then(quench_runtime::staged::typed_elements::NativeKind::new)
            .is_some()
    }

    /// `row` on `state`, leaving at `exit`, whose value (a read's) goes to `join`.
    pub(super) fn row_arm(
        &mut self,
        state: &mut State,
        (row, destination, exit, join): (
            Operation<ir::Value, EmitProof>,
            Option<Register>,
            ir::Block,
            ir::Block,
        ),
    ) {
        let value = self.step(state, frame::Edges::ValueGuarded { miss: exit }, row);
        self.goto(
            join,
            &match (value, destination) {
                (Step::Value(value), Some(_)) => vec![value],
                _ => Vec::new(),
            },
        );
    }

    /// Holds the typed view of `bits` for the arms of a row (`Held::TypedValues`), returning the view held before.
    fn hold_typed_view(
        &mut self,
        (bits, kind): (
            ir::Value,
            Option<quench_runtime::staged::typed_elements::NativeKind>,
        ),
        destination: Option<Register>,
        other: ir::Block,
    ) -> Option<frame_elements::Held> {
        let view = self.typed_view_here(
            (bits, kind),
            destination.is_none(),
            other,
            destination.is_some(),
        );
        self.flow
            .held_view
            .replace(frame_elements::Held::TypedValues(view))
    }

    /// The arms of `row_or_typed` past its direct array test, each from `entry`: the row over the typed view proved here
    /// (`Held::TypedValues`); a base that is no typed array leaves at `exit` for a read (as the row's array proof would),
    /// and takes the row's VM store for a write. The arms' states.
    pub(super) fn typed_arms(
        &mut self,
        entry: &State,
        (bits, kind): (
            ir::Value,
            Option<quench_runtime::staged::typed_elements::NativeKind>,
        ),
        (row, destination, exit, join): (
            Operation<ir::Value, EmitProof>,
            Option<Register>,
            ir::Block,
            ir::Block,
        ),
    ) -> Vec<State> {
        let other = if destination.is_some() {
            exit
        } else {
            self.builder.create_block()
        };
        let held = self.hold_typed_view((bits, kind), destination, other);
        let mut arms = vec![entry.clone()];
        self.row_arm(&mut arms[0], (row, destination, exit, join));
        self.flow.held_view = held;
        if other != exit {
            self.builder.switch_to_block(other);
            arms.push(entry.clone());
            self.row_arm(&mut arms[1], (row, destination, exit, join));
        }
        arms
    }

    /// The view of the typed array `bits` (of any native kind), proved here as a loop's entering edge
    /// proves it (`hoist_typed_view`): a base no loop array holds, which the dense row declined.
    /// Unpublished, a view is the VM's to publish (`hoist_typed_view`'s slow arm), else `miss` is taken at once.
    pub(super) fn typed_view_here(
        &mut self,
        (bits, kind): (
            ir::Value,
            Option<quench_runtime::staged::typed_elements::NativeKind>,
        ),
        writable: bool,
        miss: ir::Block,
        publish: bool,
    ) -> TypedView<ir::Value> {
        let mut declare = |ty| self.builder.declare_var(ty);
        let variables = ArrayVariables {
            bits: declare(types::I64),
            values: declare(types::I64),
            length: declare(types::I64),
            kind: declare(types::I64),
            room: declare(types::I32),
        };
        let access = ViewAccess { kind, writable };
        if publish {
            self.hoist_typed_view(access, bits, variables, miss)
        } else {
            self.prove_typed_view_into(variables, bits, access, miss)
        }
        let mut used = |variable| self.builder.use_var(variable);
        let kind = match kind {
            Some(native) => ViewKind::Static(native),
            None => ViewKind::Dynamic(used(variables.kind)),
        };
        TypedView {
            values: used(variables.values),
            length: used(variables.length),
            kind,
            within: false,
        }
    }
}
