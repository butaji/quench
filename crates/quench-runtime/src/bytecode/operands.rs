//! The operand encodings an instruction's fields carry: a register, constant, field or local
//! operand (`Operand`), a field read's base (`FieldBase`) and lookup (`FieldLookup`). Plain data
//! over `Register` and `Atom`, so the stencil build (`quench-bjit`) mounts this file as the runtime
//! does and the staged rows decode one encoding.

use crate::bytecode::{Atom, Register};

pub const SET_THIS_REGISTER: u16 = 1 << 14;
pub const REGISTER_MASK: u16 = SET_THIS_REGISTER - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Operand(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum OperandKind {
    Register = 0,
    Constant = 1,
    Field = 2,
    Local = 3,
}

impl Operand {
    const TAG_SHIFT: u16 = 14;
    pub const PAYLOAD_MASK: u16 = (1 << Self::TAG_SHIFT) - 1;

    #[inline]
    pub const fn kind(self) -> Option<OperandKind> {
        match self.0 >> Self::TAG_SHIFT {
            tag if tag == OperandKind::Register as u16 => Some(OperandKind::Register),
            tag if tag == OperandKind::Constant as u16 => Some(OperandKind::Constant),
            tag if tag == OperandKind::Field as u16 => Some(OperandKind::Field),
            tag if tag == OperandKind::Local as u16 => Some(OperandKind::Local),
            _ => None,
        }
    }

    /// The operand of `kind` at `payload`. Built from a kind the caller knows statically, its kind reads fold.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn new(kind: OperandKind, payload: u16) -> Self {
        debug_assert!(payload <= Self::PAYLOAD_MASK);
        Self(((kind as u16) << Self::TAG_SHIFT) | payload)
    }

    #[inline]
    pub fn register(value: Register) -> Self {
        Self::new(OperandKind::Register, value.raw())
    }

    /// A constant-pool operand, when the pool index fits the operand payload;
    /// larger programs load the constant into a register instead.
    #[inline]
    pub fn constant(index: u32) -> Option<Self> {
        u16::try_from(index)
            .ok()
            .filter(|index| *index <= Self::PAYLOAD_MASK)
            .map(|index| Self::new(OperandKind::Constant, index))
    }

    #[inline]
    pub fn local(slot: u16) -> Self {
        Self::new(OperandKind::Local, slot)
    }

    #[cfg(test)]
    #[inline]
    pub(crate) fn tag(self) -> u16 {
        self.0 >> Self::TAG_SHIFT
    }

    #[inline]
    pub fn payload(self) -> u16 {
        self.0 & Self::PAYLOAD_MASK
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn register_index(self) -> Option<Register> {
        (self.kind() == Some(OperandKind::Register)).then(|| Register::from_raw(self.payload()))
    }

    /// The operand's kind and payload read together as one `OperandRef`. `constant_index`,
    /// `field_index` and `local_index` project it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn decode(self) -> Option<OperandRef> {
        let payload = self.0 & Self::PAYLOAD_MASK;
        match self.kind() {
            Some(OperandKind::Register) => Some(OperandRef::Register(Register::from_raw(payload))),
            Some(OperandKind::Constant) => Some(OperandRef::Constant(payload)),
            Some(OperandKind::Field) => Some(OperandRef::Field(payload)),
            Some(OperandKind::Local) => Some(OperandRef::Local(payload)),
            None => None,
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn constant_index(self) -> Option<u16> {
        match self.decode() {
            Some(OperandRef::Constant(index)) => Some(index),
            _ => None,
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn field_index(self) -> Option<u16> {
        match self.decode() {
            Some(OperandRef::Field(index)) => Some(index),
            _ => None,
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn local_index(self) -> Option<u16> {
        match self.decode() {
            Some(OperandRef::Local(index)) => Some(index),
            _ => None,
        }
    }
}

/// An operand's payload, typed by the kind it was encoded with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperandRef {
    Register(Register),
    Constant(u16),
    Field(u16),
    Local(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct FieldBase(pub u16);

impl FieldBase {
    pub const THIS: Self = Self(u16::MAX);
    pub const NESTED: u16 = u16::MAX - 1;
    const LOCAL_FLAG: u16 = 0x4000;

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn register(value: Register) -> Self {
        debug_assert!(value.raw() <= REGISTER_MASK);
        Self(value.raw())
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn register_index(self) -> Option<Register> {
        (self.0 <= REGISTER_MASK).then(|| Register::from_raw(self.0))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn local(value: u16) -> Option<Self> {
        (value <= REGISTER_MASK).then_some(Self(Self::LOCAL_FLAG | value))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn local_index(self) -> Option<u16> {
        (self.0 & Self::LOCAL_FLAG != 0 && self.0 & !(Self::LOCAL_FLAG | REGISTER_MASK) == 0)
            .then_some(self.0 & REGISTER_MASK)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldLookup {
    Atom {
        atom: Atom,
        base: FieldBase,
        cache_site: u16,
    },
    Site(usize),
}

/// The order of the registers in a counted loop, shared by the producer,
/// validator, staged projections and exact fallback.
#[repr(u16)]
enum LoopSlot {
    Counter,
    Limit,
    Step,
    Remaining,
    Mode,
}

pub const LOOP_WINDOW_LEN: u16 = LoopSlot::Mode as u16 + 1;

/// A counted loop's register window. The producer reserves the full width
/// and bytecode validation checks it before the row can execute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct LoopWindow(Register);

impl LoopWindow {
    /// The five live homes in counter, limit, step, remaining and mode order.
    pub const fn registers(self) -> [Register; LOOP_WINDOW_LEN as usize] {
        [self.counter(), self.limit(), self.step(), self.remaining(), self.mode()]
    }

    /// The exclusive end must fit the register file.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn new(base: Register) -> Option<Self> {
        base.raw().checked_add(LOOP_WINDOW_LEN).map(|_| Self(base))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn from_base(base: Register) -> Self {
        Self(base)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn counter(self) -> Register {
        self.0.offset(LoopSlot::Counter as u16)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn limit(self) -> Register {
        self.0.offset(LoopSlot::Limit as u16)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn step(self) -> Register {
        self.0.offset(LoopSlot::Step as u16)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn remaining(self) -> Register {
        self.0.offset(LoopSlot::Remaining as u16)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn mode(self) -> Register {
        self.0.offset(LoopSlot::Mode as u16)
    }

    /// The window registers `CountedLoopPrep` writes: the counter, the remaining count and the mode.
    pub const fn prepared(self) -> [Register; 3] {
        [self.counter(), self.remaining(), self.mode()]
    }

    /// The window registers `CountedLoopStep` writes: the counter and the remaining count.
    pub const fn stepped(self) -> [Register; 2] {
        [self.counter(), self.remaining()]
    }
}

/// A run of consecutive registers: a call's arguments, an object literal's values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegisterWindow {
    pub base: Register,
    pub count: u16,
}

impl RegisterWindow {
    /// The exclusive end can be wider than a register while validating a window.
    #[inline]
    pub const fn end(self) -> u32 {
        self.base.raw() as u32 + self.count as u32
    }

    #[inline]
    pub fn contains(self, register: Register) -> bool {
        self.base <= register && u32::from(register.raw()) < self.end()
    }

    /// Consecutive register identities, including the empty window.
    #[inline]
    pub fn registers(self) -> impl ExactSizeIterator<Item = Register> + DoubleEndedIterator + Clone {
        (self.base.raw()..self.base.offset(self.count).raw()).map(Register::from_raw)
    }

    /// The window's last register, when it has one.
    pub fn last(self) -> Option<Register> {
        self.count.checked_sub(1).map(|offset| self.base.offset(offset))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstructArguments {
    Registers(RegisterWindow),
    Array(Register),
}
