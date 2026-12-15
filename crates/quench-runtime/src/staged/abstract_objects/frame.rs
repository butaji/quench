//! The abstract frame's rows on objects: a named read and store of a base, an allocation's record and
//! an element definition. The reads and cells they run are `abstract_objects`' `Abstract` methods.

use super::ELEMENTS;
use crate::bytecode::{FieldBase, FieldLookup, Register};
use crate::staged::abstract_frame::{AbstractFrame, Access, Effect, Slot};
use crate::staged::abstract_half::AbstractHalf;
use crate::staged::abstract_stage::{Abstract, AbstractValue};
use crate::staged::abstract_word::AbstractCond;
use crate::staged::{Allocation, AllocationFrame, ArenaStage, Frame, NamedStore, NumericFrame};
use crate::typed_ir::Type;
use crate::ValueType;

impl AbstractFrame {
    /// The base a named read's lookup reads from: a register, `this`, or a local slot.
    fn base(&mut self, stage: &mut Abstract, base: FieldBase) -> Slot {
        match (base.register_index(), base.local_index()) {
            (Some(register), _) => self.slot(register),
            _ if base == FieldBase::THIS => self.this,
            (None, Some(slot)) => self.local_read(stage, slot),
            (None, None) => Slot::ANY,
        }
    }

    /// The objects an allocation writes at once: a literal's registers as its atoms' cells.
    #[cold]
    fn fill(&self, stage: &mut Abstract, record: Slot, allocation: Allocation) -> bool {
        match allocation {
            Allocation::ObjectPair {
                site,
                first,
                second,
            } => {
                return stage.literal(record, site, [first, second].into_iter().map(|r| self.slot(r)));
            }
            Allocation::ObjectLiteral { site, window } => {
                let values = (0..window.count).map(|at| self.slot(window.base.offset(at)));
                return stage.literal(record, site, values);
            }
            Allocation::ArrayOf { elements, .. } => {
                for register in elements.registers() {
                    stage.named_store(record, ELEMENTS, self.slot(*register));
                }
            }
            Allocation::ConstArray { .. } | Allocation::Template { .. } => {
                stage.store_property(record, ELEMENTS, Slot::ANY, true);
            }
            Allocation::Empty |
            Allocation::Array { .. } |
            Allocation::RegExp { .. } |
            Allocation::Closure { .. } |
            Allocation::Concat { .. } => {}
        }
        allocation.empty_kind().is_some()
    }

    /// The type of the record `allocation` makes at `value`. A closure's captures are bound to its site here.
    fn allocated_type(&self, stage: &mut Abstract, value: AbstractValue, allocation: Allocation) -> Type {
        match allocation {
            Allocation::Closure { function } => {
                stage.closure_created(function, &self.stored);
                if let &[site] = stage.sites(value) {
                    stage.capture_slots(site, self.at.0, &self.stored);
                }
                Type::language(ValueType::Function)
            }
            Allocation::Concat { .. } => Type::language(ValueType::String),
            Allocation::Empty |
            Allocation::Array { .. } |
            Allocation::ArrayOf { .. } |
            Allocation::RegExp { .. } |
            Allocation::ConstArray { .. } |
            Allocation::ObjectPair { .. } |
            Allocation::ObjectLiteral { .. } |
            Allocation::Template { .. } => Type::language(ValueType::Object),
        }
    }

    /// The effect an allocation leaves on this frame: the empty record or static descriptor it makes, or an
    /// array it allocates.
    fn note_allocation(&mut self, stage: &mut Abstract, value: AbstractValue, allocation: Allocation, empty: bool) {
        if let &[site] = stage.sites(value) {
            if empty || stage.static_descriptor(site) {
                self.effect = Some(Effect::EmptyRecord(site));
            } else if matches!(allocation, Allocation::Array { .. } | Allocation::ArrayOf { .. }) {
                self.effect = Some(Effect::Allocated(site));
            }
        }
    }
}

impl<T: AbstractHalf<Word = AbstractValue, Cond = AbstractCond, Miss = ()> + ArenaStage> NumericFrame<T> for AbstractFrame {
    fn field_load(
        &mut self,
        stage: &mut T,
        lookup: FieldLookup,
        destination: Register,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        let read = match lookup {
            FieldLookup::Atom { atom, base, .. } => {
                let base = self.base(stage, base);
                let read = stage.reading(self.at.1, |s| s.read_field(base, atom, &self.stored));
                self.named_result(stage, base, atom, destination, read)
            }
            FieldLookup::Site(_) => Slot::ANY,
        };
        Some((read.value, read.ty))
    }

    fn field_store(&mut self, stage: &mut T, store: NamedStore) -> Option<AbstractValue> {
        let stage = stage.abstract_half();
        let base = store.object.map_or(self.this, |object| self.slot(object));
        self.effect = Some(Effect::Field {
            base,
            atom: store.atom,
            access: Access::Store(store.value),
        });
        stage.writing(self.at.1, |s| s.named_store(base, store.atom, self.slot(store.value)));
        self.remember_field(stage, store.object, store.atom);
        Some(AbstractValue::TOP)
    }
}

/// An allocation is a record of its site (`Abstract::allocate`); a closure is a function, a
/// concatenation a string, any other literal an object.
impl<T: AbstractHalf<Word = AbstractValue, Cond = AbstractCond, Miss = ()>> AllocationFrame<T> for AbstractFrame {
    fn allocate_value(
        &mut self,
        stage: &mut T,
        destination: Register,
        allocation: Allocation,
        _proof: <T as crate::staged::Stage>::Proof,
    ) -> Option<AbstractValue> {
        let stage = stage.abstract_half();
        // A literal belongs to the summary that constructs it. Sharing
        // the lexical position across versions would rejoin their cells.
        // Closure sites still identify the lexical environment.
        let mut at = self.at;
        if stage.objects.key_rule == crate::bytecode::KeyRule::TypedValue
            && matches!(allocation, Allocation::ObjectLiteral { .. } | Allocation::ObjectPair { .. })
            && let Some(body) = stage.readers.summary()
        {
            at.0 = body;
        }
        let value = stage.allocate(at, allocation);
        let ty = self.allocated_type(stage, value, allocation);
        let empty = self.fill(stage, Slot { value, ty }, allocation);
        self.note_allocation(stage, value, allocation, empty);
        self.write(stage, destination, value, ty);
        Some(value)
    }

    /// An element definition stores the value whose register the row read last (`Frame::tagged`).
    fn define_element(
        &mut self,
        stage: &mut T,
        array: AbstractValue,
        _index: u32,
        value: AbstractValue,
    ) -> Option<()> {
        let stage = stage.abstract_half();
        let value = self
            .tagged
            .filter(|slot| slot.value == value)
            .unwrap_or(Slot { value, ..Slot::ANY });
        let array = Slot {
            value: array,
            ty: Type::language(ValueType::Object),
        };
        self.effect = Some(Effect::Element {
            base: array,
            bounded: true,
            write: Some(value),
        });
        stage.store_property(array, ELEMENTS, value, true);
        Some(())
    }
}
