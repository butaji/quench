//! The abstract frame: the register file every row runs on in the analysis (`abstract_stage`),
//! each register an abstract word with the type the rows proved of it. A Number register holds its
//! machine word (an int32's low 32 bits, a binary64's IEEE bits), as the closed projection's
//! frame does, so a row reads the representation its type names and the facts this frame derives
//! are the facts that frame is given. The frame only records: the control a row ends in and the
//! refinements it proves for each edge are the driver's to apply.

use crate::staged::abstract_half::AbstractHalf;
use super::abstract_stage::{Abstract, AbstractValue};
use crate::bytecode::{Atom, OperandRef};
use super::abstract_word::{AbstractCond, AbstractWord};
use super::{Constant, Edge, Frame};
use crate::bytecode::{Operand, Register};
use crate::typed_ir::{IntRange, Lattice, Reals, Type};
use std::rc::Rc;

mod edges;
mod slots;
mod copies;
mod registers;
pub use registers::{Registers, Snapshot};
pub use edges::{Compared, NOTHING_COMPARED, TableEntries};

/// A register: its word and the type the rows proved of its value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub value: AbstractValue,
    pub ty: Type,
}

impl Slot {
    /// `self`, grown from `old` once too often, widened: its numbers to their widened ranges and
    /// any word, its type widened; the sites it names stay, since they are finitely many.
    pub fn widened(mut self, old: Self) -> Self {
        if self.value != old.value {
            self.value.reals = self.value.reals().widen(old.value.reals());
            self.value.ints = old.value.ints.widen(self.value.ints);
            self.value.word = AbstractWord::TOP;
        }
        self.ty = old.ty.widen(self.ty);
        self
    }

    /// A refinement can rule out every value on one edge. Neither the
    /// discarded word nor its sites contribute to the other edge.
    pub fn join(self, stage: &mut Abstract, other: Self) -> Self {
        self.join_delta(stage, &other, false).unwrap_or(self)
    }

    // Equal facts stay in their original representation. Reconstructing
    // binary64 bounds from an int32 word would change a stable fact.
    fn join_distinct(self, stage: &mut Abstract, other: Self) -> Self {
        if self.ty == Type::NEVER {
            return other;
        }
        if other.ty == Type::NEVER {
            return self;
        }
        let (left, right) = (self.beside(other), other.beside(self));
        let mut value = stage.join(left.value, right.value);
        let immediate = |slot: Self| slot.ty.is_subtype(Type::IMMEDIATE);
        match (immediate(self), immediate(other)) {
            (true, false) => value.points = other.value.points,
            (false, true) => value.points = self.value.points,
            _ => {}
        }
        // The Numbers a word may be are those of the sides that may hold one: `undefined` beside a Number adds no
        // NaN to them (its bits read as a binary64 are one), so a row's Number path reads the Number side's alone.
        match (left.holds_numbers(), right.holds_numbers()) {
            (true, false) => value.reals = left.value.reals(),
            (false, true) => value.reals = right.value.reals(),
            _ => {}
        }
        Self {
            value,
            ty: self.ty.join(other.ty),
        }
    }

    /// Whether the slot may hold a Number: its reals then describe it.
    fn holds_numbers(self) -> bool {
        self.ty != Type::NEVER && !self.ty.is_subtype(Type::NUMBER.complement_languages())
    }

    /// `self` as a join with `other` reads it: an int32's word is its low 32 bits, which mean
    /// nothing beside a binary64's word, so where `other` holds a Number that is no int32 the int32
    /// side joins as the binary64s of its range.
    fn beside(self, other: Self) -> Self {
        let defined = !other.value.word.is_bottom();
        match self.ty.int_range() {
            Some(range) if self.ty.is_int32() && defined && !other.ty.is_int32() => {
                let range = range.intersect(self.value.ints).unwrap_or(range);
                Self {
                    value: AbstractValue {
                        points: self.value.points,
                        ..AbstractValue::number(Reals::of_ints(range))
                    },
                    ty: self.ty,
                }
            }
            _ => self,
        }
    }

    /// A register no path has defined: what the solve starts from.
    pub const UNSET: Self = Self {
        value: AbstractValue::BOTTOM,
        ty: Type::NEVER,
    };

    /// A register of any value.
    pub const ANY: Self = Self {
        value: AbstractValue::TOP,
        ty: Type::ANY,
    };
}

/// Where a row sends control: on along a branch whose outcome the stage may know, to the jump
/// target, out of the frame, or through a table to the entries its selector may pick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AbstractControl {
    Branch(AbstractCond),
    Jump,
    Table(TableEntries),
    Return(Register),
    Raise(Register),
}

mod effects;
pub(super) use effects::NormalResults;
pub use effects::{Access, Effect, LiteralChoice, TextPart};
pub use super::abstract_arith::text_word;

/// The abstract register file of one activation, and what the running row proved for its edges.
#[derive(Clone, Debug)]
pub struct AbstractFrame {
    pub(super) copies: copies::Copies,
    pub(super) present: Option<super::abstract_flow::PresentField>,
    pub slots: Registers,
    pub this: Slot,
    /// The types rows proved of registers along the edges of the jump they end in (`Frame::refine`).
    pub refinements: Vec<(Register, Type, Edge)>,
    /// How many joins grew this frame where it enters its block (the driver's widening count).
    pub rounds: u32,
    /// The program constants the function's operands name, as the decode context types them.
    pub constants: Constants,
    /// The (function, pc) of the running row: its allocation site.
    pub at: (u32, u32),
    /// The current row's effect, consumed before the next row.
    pub effect: Option<Effect>,
    /// The register whose tagged word a row read last, for a store that takes only the word
    /// (`Frame::store_capture`) to keep its type.
    pub tagged: Option<Slot>,
    /// The last two Number operands the running row read, with the words it read them as: the
    /// operands a relation compares (`edges`).
    pub compared: Compared,
    /// The Numbers rows proved of binary64 registers along the edges of their jump.
    pub bounds: Vec<(Register, Reals, Edge)>,
    /// The bindings of one instance (`Abstract::single`) every path here stored before reaching
    /// it, its callers' paths included: a read of one sees no `undefined` it started as.
    pub stored: Vec<super::abstract_bindings::Stored>,
}

/// A function's constant operands, indexed by pool index, shared by every frame of its solve.
#[derive(Clone, Default)]
pub struct Constants(pub Rc<[Option<Constant>]>);

impl std::fmt::Debug for Constants {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} constants", self.0.iter().flatten().count())
    }
}

/// Two frames are equal where their registers are: the refinements and the widening count are
/// the driver's bookkeeping, not facts.
impl PartialEq for AbstractFrame {
    fn eq(&self, other: &Self) -> bool {
        self.slots == other.slots && self.this == other.this && self.stored == other.stored && self.copies == other.copies
    }
}

impl AbstractFrame {
    #[cold]
    fn with_slots(slots: Registers, this: Slot) -> Self {
        Self {
            copies: copies::Copies::default(),
            present: None,
            slots,
            this,
            refinements: Vec::new(),
            rounds: 0,
            constants: Constants::default(),
            at: (0, 0),
            effect: None,
            tagged: None,
            compared: NOTHING_COMPARED,
            bounds: Vec::new(),
            stored: Vec::new(),
        }
    }

    pub(super) fn slot(&self, register: Register) -> Slot {
        self.slots
            .get(register.index())
            .copied()
            .unwrap_or(Slot::ANY)
    }

    /// An operand's slot: a register's or a constant's (`operand_slot`), or a local slot's as the
    /// stage binds it.
    pub(super) fn operand_in(&mut self, stage: &mut Abstract, operand: Operand) -> Option<Slot> {
        match operand.decode()? {
            OperandRef::Local(slot) => Some(self.local(stage, slot)),
            OperandRef::Register { .. } |
            OperandRef::Constant { .. } |
            OperandRef::Field { .. } => self.operand_slot(operand),
        }
    }

    /// A register's slot, or a constant operand's as the stage resolved it (`Abstract::constant_operand`).
    pub(super) fn operand_slot(&self, operand: Operand) -> Option<Slot> {
        match operand.decode()? {
            OperandRef::Register(register) => Some(self.slot(register)),
            OperandRef::Constant(_) => self.pooled(operand).map(|constant| {
                let (value, ty) = constant_word(constant);
                Slot { value, ty }
            }),
            OperandRef::Field(_) | OperandRef::Local(_) => None,
        }
    }

    /// The program constant `operand` names, where it names one the solve typed.
    pub(super) fn pooled(&self, operand: Operand) -> Option<Constant> {
        operand
            .constant_index()
            .and_then(|index| self.constants.0.get(usize::from(index)).copied().flatten())
    }

    /// The pointwise join with `other`: the registers and receiver either path reaches.
    pub fn join(&mut self, stage: &mut Abstract, other: &Self) -> bool {
        self.merge(stage, other, false)
    }

    /// A call entry can be recursive. Only backedges can cycle within a body.
    /// Count actual growth on every edge, including forward edges.
    pub(super) fn join_round(&mut self, stage: &mut Abstract, incoming: &Self, cyclic: bool) -> bool {
        let widen = cyclic && crate::dataflow::widens_at(self.rounds + 1);
        let grew = self.merge(stage, incoming, widen);
        self.rounds += u32::from(grew);
        grew
    }

    fn merge(&mut self, stage: &mut Abstract, other: &Self, widen: bool) -> bool {
        let mut grew = false;
        if let Some(joined) = self.this.join_delta(stage, &other.this, false) {
            self.this = joined;
            grew = true;
        }
        // A binding is stored on every path here only where it is on each joined one.
        grew |= super::abstract_bindings::Stored::intersect(&mut self.stored, &other.stored);
        if self.present.is_some() && self.present != other.present {
            self.present = None;
            grew = true;
        }
        grew |= self.copies.intersect(&other.copies);
        grew |= self.slots.join(stage, &other.slots, widen);
        grew
    }

    /// Narrows `register` to `ty` for the successor of `edge` (a row's refinement).
    pub fn narrow(&mut self, register: Register, ty: Type) {
        self.slots.refine(register, |slot| {
            if !ty.is_subtype(slot.ty) {
                // A set of language types the test left (`!= null` on its other edge): the slot's values among them.
                if let Some(bits) = ty.language_bits() {
                    slot.ty = slot.ty.retain_languages(bits);
                    if slot.ty == Type::NEVER {
                        *slot = Slot::UNSET;
                    }
                }
                return;
            }
            slot.ty = ty;
            if let Some(range) = ty.int_range() {
                slot.value.word = slot.value.word.meet(super::abstract_stage::int_word(range));
                slot.value.ints = slot.value.ints.intersect(range).unwrap_or(range);
            }
        });
    }
}

pub use slots::constant_word;

/// The int32 an int32 word may hold.
fn int_type(value: AbstractValue) -> Type {
    Type::int(super::abstract_stage::int_range(value))
}

impl<T: AbstractHalf<Word = AbstractValue, Cond = AbstractCond, Miss = ()>> Frame<T> for AbstractFrame {
    fn this_value(&mut self, _stage: &mut T) -> Option<(AbstractValue, Type)> {
        Some((self.this.value, self.this.ty))
    }
    type Fact = Type;
    type Control = AbstractControl;

    fn fact(&self, register: Register) -> Type {
        self.slot(register).ty
    }
    fn register_type(&self, register: Register) -> Option<Type> {
        Some(self.slot(register).ty)
    }
    fn refine(&mut self, register: Register, ty: Type, edge: Edge) {
        self.refinements.push((register, ty, edge));
    }
    fn read(&mut self, _stage: &mut T, register: Register) -> AbstractValue {
        self.slot(register).value
    }
    fn tagged(&mut self, _stage: &mut T, register: Register) -> AbstractValue {
        let slot = self.slot(register);
        self.tagged = Some(slot);
        slot.value
    }
    /// Function naming changes only the closure's metadata. Its name
    /// remains unknown to reads, and the closure has no residual storage.
    fn set_function_name(
        &mut self,
        stage: &mut T,
        function: AbstractValue,
        _name: Atom,
        _site: u16,
    ) -> Option<()> {
        let stage = stage.abstract_half();
        let slot = self.tagged_slot(function);
        super::abstract_program::closure(stage, slot)?;
        self.effect = Some(Effect::Virtual);
        Some(())
    }
    fn capture_slot(
        &mut self,
        stage: &mut T,
        depth: u16,
        slot: u16,
        _root: bool,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        super::abstract_bindings::read_capture(self, stage, (depth, slot))
    }
    fn store_capture(
        &mut self,
        stage: &mut T,
        depth: u16,
        slot: u16,
        value: AbstractValue,
        _fact: Type,
    ) -> Option<()> {
        let stage = stage.abstract_half();
        self.capture_store(stage, (depth, slot), value)
    }
    fn load_local(
        &mut self,
        stage: &mut T,
        slot: u16,
        _miss: Option<()>,
    ) -> Option<(AbstractValue, Type)> {
        let stage = stage.abstract_half();
        let read = self.local(stage, slot);
        self.time_copy(stage, read);
        Some((read.value, read.ty))
    }
    fn store_local(
        &mut self,
        stage: &mut T,
        slot: u16,
        value: AbstractValue,
        _miss: Option<()>,
    ) -> bool {
        let stage = stage.abstract_half();
        self.local_store(stage, slot, value);
        true
    }
    /// A write inside an arm the stage did not decide may not happen: it joins the old value.
    fn write(
        &mut self,
        stage: &mut T,
        register: Register,
        value: AbstractValue,
        fact: Type,
    ) {
        let stage = stage.abstract_half();
        let ty = match fact.int_range() {
            Some(_) => int_type(value),
            None => fact,
        };
        let at = register.index();
        let Some(&slot) = self.slots.get(at) else {
            return;
        };
        self.copies.forget(register);
        let written = match stage.undecided() {
            false => Slot { value, ty },
            true => Slot {
                value: stage.join(slot.value, value),
                ty: slot.ty.join(ty),
            },
        };
        // Even an equal write killed the copy relation, but changing no
        // facts need not detach a page shared with the entry snapshot.
        if written != slot {
            self.slots[at] = written;
        }
    }
    fn move_register(&mut self, stage: &mut T, to: Register, from: Register) -> AbstractValue {
        let stage = stage.abstract_half();
        let slot = self.slot(from);
        self.time_copy(stage, slot);
        if to != from {
            self.write(stage, to, slot.value, slot.ty);
            self.copied(stage, slot, from, to);
        }
        slot.value
    }
    fn this(&mut self, _stage: &mut T) -> AbstractValue {
        self.this.value
    }
    fn define_this(&mut self, stage: &mut T, destination: Register, this: AbstractValue) {
        let stage = stage.abstract_half();
        let ty = self.this.ty;
        self.write(stage, destination, this, ty);
    }
    fn constant(&mut self, _stage: &mut T, constant: Constant) -> (AbstractValue, Type) {
        constant_word(constant)
    }
    /// An int32's truthiness is whether it is not 0; a binary64's whether it is neither 0 nor NaN;
    /// any other register's is decided by its type where that decides it.
    fn truthiness(&mut self, stage: &mut T, register: Register) -> Option<AbstractCond> {
        let stage = stage.abstract_half();
        let slot = self.slot(register);
        if slot.ty.is_int32() {
            return Some(slot.value.word.low32().eq(AbstractWord::constant(0)).not());
        }
        if slot.ty.is_subtype(Type::NUMBER) {
            return Some(super::Stage::number_truthy(stage, slot.value));
        }
        // ToBoolean runs no code: `null` and `undefined` are false, an object is true, and any
        // other value is either.
        let objects = Type::language(crate::ValueType::Object)
            .join(Type::language(crate::ValueType::Function));
        Some(match slot.ty {
            ty if ty == Type::language(crate::ValueType::Boolean) => slot.presence(),
            ty if ty.is_subtype(Type::NULLISH) => AbstractCond::False,
            ty if ty.is_subtype(objects) => AbstractCond::True,
            _ => AbstractCond::Unknown,
        })
    }
    fn truthiness_under(
        &mut self,
        stage: &mut T,
        register: Register,
        rule: super::TruthRule,
    ) -> Option<AbstractCond> {
        let stage = stage.abstract_half();
        if rule == super::TruthRule::Coercive {
            return self.truthiness(stage, register);
        }
        Some(self.slot(register).presence())
    }

    fn branch(&mut self, stage: &mut T, condition: AbstractCond) -> AbstractControl {
        let stage = stage.abstract_half();
        if let Some(pending) = stage.take_pending() {
            self.relation_edges(pending);
        }
        if self.effect.is_none() {
            self.effect = condition.known().map(Effect::Branch);
        }
        AbstractControl::Branch(condition)
    }
    fn jump(&mut self, _stage: &mut T) -> AbstractControl {
        AbstractControl::Jump
    }
    fn branch_table(
        &mut self,
        _stage: &mut T,
        index: AbstractValue,
        entries: u32,
    ) -> Option<AbstractControl> {
        let range = int_type(index).int_range().unwrap_or(IntRange::FULL);
        Some(AbstractControl::Table(TableEntries::picked(range, entries)))
    }
    fn boolean(&mut self, stage: &mut T, condition: AbstractCond) -> (AbstractValue, Type) {
        let stage = stage.abstract_half();
        let word = super::NumericStage::cond_word(stage, condition);
        (word, Type::language(crate::ValueType::Boolean))
    }
    fn ret(&mut self, _stage: &mut T, register: Register) -> Option<AbstractControl> {
        Some(AbstractControl::Return(register))
    }
    fn raise(&mut self, _stage: &mut T, source: Register) -> Option<AbstractControl> {
        Some(AbstractControl::Raise(source))
    }
}

mod answers;
