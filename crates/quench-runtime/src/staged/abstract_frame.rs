//! The abstract frame: the register file every row runs on in the analysis (`abstract_stage`),
//! each register an abstract word with the type the rows proved of it. A Number register holds its
//! machine word (an int32's low 32 bits, a binary64's IEEE bits), as the closed projection's
//! frame does, so a row reads the representation its type names and the facts this frame derives
//! are the facts that frame is given. The frame only records: the control a row ends in and the
//! refinements it proves for each edge are the driver's to apply.

use super::abstract_stage::{Abstract, AbstractValue};
use super::abstract_word::{AbstractCond, AbstractWord};
use super::{Constant, Edge, Float64, Frame, Int32, IntFact, IntOf, NumberFact, NumberOf};
use crate::bytecode::{Operand, OperandKind, Register};
use crate::typed_ir::{IntRange, Reals, Type};
use std::rc::Rc;

#[path = "abstract_frame/edges.rs"]
mod edges;
#[path = "abstract_frame/slots.rs"]
mod slots;
pub use edges::{Compared, NOTHING_COMPARED, TableEntries};

/// A register: its word and the type the rows proved of its value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub value: AbstractValue,
    pub ty: Type,
}

impl Slot {
    /// The values either of two paths reaches.
    pub fn join(self, stage: &mut Abstract, other: Self) -> Self {
        Self {
            value: stage.join(self.value, other.value),
            ty: self.ty.join(other.ty),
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

/// The abstract register file of one activation, and what the running row proved for its edges.
#[derive(Clone, Debug)]
pub struct AbstractFrame {
    pub slots: Vec<Slot>,
    pub this: Slot,
    /// The types rows proved of registers along the edges of the jump they end in (`Frame::refine`).
    pub refinements: Vec<(Register, Type, Edge)>,
    /// How many joins grew this frame where it enters its block (the driver's widening count).
    pub rounds: u32,
    /// The program constants the function's operands name, as the decode context types them.
    pub constants: Constants,
    /// The (function, pc) of the running row: its allocation site.
    pub at: (u32, u32),
    /// The call site the running row reached, for the driver to realize (`CallFrame::call_helper`).
    pub called: Option<super::Invocation>,
    /// The register whose tagged word a row read last, for a store that takes only the word
    /// (`Frame::store_capture`) to keep its type.
    pub tagged: Option<Slot>,
    /// The last two Number operands the running row read, with the words it read them as: the
    /// operands a relation compares (`edges`).
    pub compared: Compared,
    /// The Numbers rows proved of binary64 registers along the edges of their jump.
    pub bounds: Vec<(Register, Reals, Edge)>,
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
        self.slots == other.slots && self.this == other.this
    }
}

impl AbstractFrame {
    #[cold]
    pub fn new(registers: usize, this: Slot) -> Self {
        Self {
            slots: vec![Slot::UNSET; registers],
            this,
            refinements: Vec::new(),
            rounds: 0,
            constants: Constants::default(),
            at: (0, 0),
            called: None,
            tagged: None,
            compared: NOTHING_COMPARED,
            bounds: Vec::new(),
        }
    }

    fn slot(&self, register: Register) -> Slot {
        self.slots
            .get(usize::from(register))
            .copied()
            .unwrap_or(Slot::ANY)
    }

    /// A register's slot, or a constant operand's as the stage resolved it (`Abstract::constant_operand`).
    fn operand_slot(&self, operand: Operand) -> Option<Slot> {
        match operand.kind()? {
            OperandKind::Register => Some(self.slot(operand.payload())),
            OperandKind::Constant => self.pooled(operand).map(|constant| {
                let (value, ty) = constant_word(constant);
                Slot { value, ty }
            }),
            OperandKind::Field | OperandKind::Local => None,
        }
    }

    /// The program constant `operand` names, where it names one the solve typed.
    fn pooled(&self, operand: Operand) -> Option<Constant> {
        (operand.kind() == Some(OperandKind::Constant))
            .then(|| {
                self.constants
                    .0
                    .get(usize::from(operand.payload()))
                    .copied()
                    .flatten()
            })
            .flatten()
    }

    /// The pointwise join with `other`: the registers either path reaches.
    pub fn join(&mut self, stage: &mut Abstract, other: &Self) -> bool {
        let mut grew = false;
        for (slot, incoming) in self.slots.iter_mut().zip(&other.slots) {
            let joined = slot.join(stage, *incoming);
            grew |= joined != *slot;
            *slot = joined;
        }
        grew
    }

    /// Widens every word that grew since `before` to any word (its type widens in `join`).
    pub fn widen(&mut self, before: &Self) {
        for (slot, old) in self.slots.iter_mut().zip(&before.slots) {
            if slot.value != old.value {
                slot.value.reals = slot.value.reals().widen(old.value.reals());
                slot.value.word = AbstractWord::TOP;
            }
            slot.ty = old.ty.widen(slot.ty);
        }
    }

    /// Narrows `register` to `ty` for the successor of `edge` (a row's refinement).
    pub fn narrow(&mut self, register: Register, ty: Type) {
        if let Some(slot) = self.slots.get_mut(usize::from(register)) {
            if !ty.is_subtype(slot.ty) {
                return;
            }
            slot.ty = ty;
            if let Some(range) = ty.int_range() {
                slot.value.word = slot.value.word.meet(super::abstract_stage::int_word(range));
            }
        }
    }
}

/// A Number constant as its machine word (an int32's low bits, else its binary64), as the closed
/// frame holds it; any other constant as its value's bits, typed as its value alone types it where
/// the constant keeps no type.
pub fn constant_word(constant: Constant) -> (AbstractValue, Type) {
    match constant.value.as_number() {
        Some(number)
            if number == f64::from(number as i32)
                && !(number == 0.0 && number.is_sign_negative()) =>
        {
            (
                AbstractValue::constant(u64::from(number as i32 as u32)),
                Type::int(IntRange::singleton(number as i32)),
            )
        }
        Some(number) => (AbstractValue::constant(number.to_bits()), Type::NUMBER),
        None => {
            let ty = match constant.ty.is_any() {
                true => Type::immediate(constant.value),
                false => constant.ty,
            };
            (AbstractValue::constant(constant.value.to_bits()), ty)
        }
    }
}

/// The int32 an int32 word may hold.
fn int_type(word: AbstractWord) -> Type {
    let low = word.low32();
    let sign = u64::from(u32::MAX >> 1);
    let range = match (low.low(), low.high()) {
        (from, to) if to <= sign => IntRange {
            min: from as i64,
            max: to as i64,
        },
        (from, to) if from > sign => IntRange {
            min: i64::from(from as u32 as i32),
            max: i64::from(to as u32 as i32),
        },
        _ => IntRange::FULL,
    };
    Type::int(range)
}

impl Frame<Abstract> for AbstractFrame {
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
    fn read(&mut self, _stage: &mut Abstract, register: Register) -> AbstractValue {
        self.slot(register).value
    }
    fn tagged(&mut self, _stage: &mut Abstract, register: Register) -> AbstractValue {
        let slot = self.slot(register);
        self.tagged = Some(slot);
        slot.value
    }
    fn capture_slot(
        &mut self,
        stage: &mut Abstract,
        depth: u16,
        slot: u16,
        _root: bool,
    ) -> Option<(AbstractValue, Type)> {
        super::abstract_bindings::read_capture(self, stage, (depth, slot))
    }
    fn store_capture(
        &mut self,
        stage: &mut Abstract,
        depth: u16,
        slot: u16,
        value: AbstractValue,
    ) -> Option<()> {
        self.capture_store(stage, (depth, slot), value)
    }
    /// A write inside an arm the stage did not decide may not happen: it joins the old value.
    fn write(
        &mut self,
        stage: &mut Abstract,
        register: Register,
        value: AbstractValue,
        fact: Type,
    ) {
        let ty = match fact.int_range() {
            Some(_) => int_type(value.word),
            None => fact,
        };
        let Some(slot) = self.slots.get_mut(usize::from(register)) else {
            return;
        };
        *slot = match stage.undecided() {
            false => Slot { value, ty },
            true => Slot {
                value: stage.join(slot.value, value),
                ty: slot.ty.join(ty),
            },
        };
    }
    fn this(&mut self, _stage: &mut Abstract) -> AbstractValue {
        self.this.value
    }
    fn define_this(&mut self, stage: &mut Abstract, destination: Register, this: AbstractValue) {
        let ty = self.this.ty;
        self.write(stage, destination, this, ty);
    }
    fn constant(&mut self, _stage: &mut Abstract, constant: Constant) -> (AbstractValue, Type) {
        constant_word(constant)
    }
    /// An int32's truthiness is whether it is not 0; a binary64's whether it is neither 0 nor NaN; any
    /// other register's is the VM's cell, which no word decides here.
    fn truthiness(&mut self, stage: &mut Abstract, register: Register) -> Option<AbstractCond> {
        let slot = self.slot(register);
        if slot.ty.is_int32() {
            return Some(slot.value.word.low32().eq(AbstractWord::constant(0)).not());
        }
        if slot.ty.is_subtype(Type::NUMBER) {
            return Some(super::Stage::number_truthy(stage, slot.value));
        }
        None
    }
    fn branch(&mut self, stage: &mut Abstract, condition: AbstractCond) -> AbstractControl {
        if let Some(pending) = stage.take_pending() {
            self.relation_edges(pending);
        }
        AbstractControl::Branch(condition)
    }
    fn jump(&mut self, _stage: &mut Abstract) -> AbstractControl {
        AbstractControl::Jump
    }
    fn branch_table(
        &mut self,
        _stage: &mut Abstract,
        index: AbstractValue,
        entries: u32,
    ) -> Option<AbstractControl> {
        let range = int_type(index.word).int_range().unwrap_or(IntRange::FULL);
        Some(AbstractControl::Table(TableEntries::picked(range, entries)))
    }
    fn boolean(&mut self, stage: &mut Abstract, condition: AbstractCond) -> (AbstractValue, Type) {
        let word = super::NumericStage::cond_word(stage, condition);
        (word, Type::language(crate::ValueType::Boolean))
    }
    fn ret(&mut self, _stage: &mut Abstract, register: Register) -> Option<AbstractControl> {
        Some(AbstractControl::Return(register))
    }
    fn raise(&mut self, _stage: &mut Abstract, source: Register) -> Option<AbstractControl> {
        Some(AbstractControl::Raise(source))
    }
}

impl super::ArithFrame<Abstract> for AbstractFrame {
    fn int_operand(
        &mut self,
        _stage: &mut Abstract,
        operand: Operand,
        _miss: (),
    ) -> Option<IntOf<Abstract>> {
        let slot = self.operand_slot(operand)?;
        let int = Int32::by_fact(slot.value, IntFact::of_type(slot.ty.machine())?);
        self.read_number(operand, slot.value);
        Some(int)
    }
    /// An int32 register holds its machine int word, so the int it holds is what `int_operand` reads.
    fn held_int(&mut self, stage: &mut Abstract, operand: Operand) -> Option<IntOf<Abstract>> {
        self.int_operand(stage, operand, ())
    }
    fn number_operand(
        &mut self,
        stage: &mut Abstract,
        operand: Operand,
        _miss: (),
    ) -> Option<NumberOf<Abstract>> {
        let slot = self.operand_slot(operand)?;
        if slot.ty.is_int32() {
            let int = Int32::by_fact(slot.value, IntFact::of_type(Type::INT32)?);
            let mut word = Float64::of_int(stage, int).word();
            word.reals = Reals::of_ints(slot.ty.int_range().unwrap_or(IntRange::FULL));
            self.read_number(operand, word);
            return Some(Float64::by_fact(word, NumberFact::float64_home()));
        }
        let number = Float64::by_fact(slot.value, NumberFact::of_type(slot.ty)?);
        self.read_number(operand, slot.value);
        Some(number)
    }
    /// A constant operand's value, read as a compared operand too (its word is the stage's own).
    fn constant_operand(&mut self, operand: Operand) -> Option<crate::Value> {
        let constant = self.pooled(operand)?;
        self.read_number(operand, AbstractValue::TOP);
        Some(constant.value)
    }
    /// ToInt32 of a Number operand: an int32 as it is, a binary64 by the stage's truncation.
    fn int32_operand(
        &mut self,
        stage: &mut Abstract,
        operand: Operand,
        miss: (),
    ) -> Option<IntOf<Abstract>> {
        let slot = self.operand_slot(operand)?;
        if slot.ty.is_int32() {
            return self.int_operand(stage, operand, miss);
        }
        let number = slot.ty.is_subtype(Type::NUMBER).then_some(slot.value)?;
        let word = super::NumericStage::to_int32(stage, number, miss)?;
        Some(Int32::by_fact(word, IntFact::int32_home()))
    }
    fn prove_number(&mut self, _stage: &mut Abstract, register: Register, _miss: ()) -> Option<()> {
        self.slot(register)
            .ty
            .is_subtype(Type::NUMBER)
            .then_some(())
    }
    fn miss(&self) {}
    fn int_fact(&self) -> Type {
        Type::INT32
    }
    fn number_fact(&self) -> Type {
        Type::NUMBER
    }
    /// Two numbers compare in int32 where both are, else in binary64.
    fn static_operands(
        &mut self,
        _stage: &mut Abstract,
        [left, right]: [Operand; 2],
    ) -> Option<super::compare::PairFact> {
        let (left, right) = (self.operand_slot(left)?.ty, self.operand_slot(right)?.ty);
        match (
            left.is_int32() && right.is_int32(),
            left.is_subtype(Type::NUMBER) && right.is_subtype(Type::NUMBER),
        ) {
            (true, _) => Some(super::compare::PairFact::Number(super::Domain::Int32)),
            (_, true) => Some(super::compare::PairFact::Number(super::Domain::Float64)),
            _ if number_and_absent(left, right) => Some(super::compare::PairFact::Absent),
            _ => None,
        }
    }
    /// A number is never `null` or `undefined`, strictly or loosely: the pair of a number and an
    /// absent value is unequal by its types.
    #[cfg(not(stencil_build))]
    fn absent_equal(
        &mut self,
        _stage: &mut Abstract,
        [left, right]: [Operand; 2],
        _strict: bool,
    ) -> Option<AbstractCond> {
        let (left, right) = (self.operand_slot(left)?.ty, self.operand_slot(right)?.ty);
        number_and_absent(left, right).then_some(AbstractCond::False)
    }
}

/// Whether one of two types is a number and the other `null` or `undefined`.
fn number_and_absent(left: Type, right: Type) -> bool {
    let number = |ty: Type| ty.is_int32() || ty.is_subtype(Type::NUMBER);
    let absent = |ty: Type| ty.is_subtype(Type::NULLISH);
    (number(left) && absent(right)) || (absent(left) && number(right))
}

impl super::PropertyFrame<Abstract> for AbstractFrame {
    type Plans = super::NoPlans;
    fn plans(&self) -> super::NoPlans {
        super::NoPlans
    }
}

impl super::ElementFrame<Abstract> for AbstractFrame {}
/// An allocation is a record of its site (`Abstract::allocate`); a closure is a function, a
/// concatenation a string, any other literal an object.
impl super::AllocationFrame<Abstract> for AbstractFrame {
    fn allocate_value(
        &mut self,
        stage: &mut Abstract,
        destination: Register,
        allocation: super::Allocation,
        _proof: (),
    ) -> Option<AbstractValue> {
        let value = stage.allocate(self.at, allocation);
        let ty = match allocation {
            super::Allocation::Closure { .. } => Type::language(crate::ValueType::Function),
            super::Allocation::Concat { .. } => Type::language(crate::ValueType::String),
            _ => Type::language(crate::ValueType::Object),
        };
        self.write(stage, destination, value, ty);
        Some(value)
    }
}
impl super::GlobalFrame<Abstract> for AbstractFrame {}
/// A call is the driver's to realize (`abstract_program`): the row's decoded site is recorded and
/// its result defined there.
impl super::CallFrame<Abstract> for AbstractFrame {
    fn call_helper(
        &mut self,
        _stage: &mut Abstract,
        site: &super::Invocation,
        _direct: Option<AbstractValue>,
    ) -> Option<AbstractValue> {
        self.called = Some(*site);
        Some(AbstractValue::TOP)
    }
}
impl super::EnvironmentFrame<Abstract> for AbstractFrame {}
impl super::NumericFrame<Abstract> for AbstractFrame {}
