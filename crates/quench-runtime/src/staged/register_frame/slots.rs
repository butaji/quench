//! The slot file a concrete frame reads and writes its registers through. A frame that keeps each register as a
//! `Value` implements `Slots`, and its `Frame<Concrete>` reads, writes and defines `this` through the functions
//! below, written once, rather than by a hand body per frame.

use crate::bytecode::Register;
use crate::value::Value;
use quench_rows::optics::Lens;

/// A concrete frame's registers as `Value`s, and how a write's word becomes one.
pub trait Slots {
    /// The static fact a write carries, which `value_of` reads the word under.
    type Fact: Copy;

    /// The value `register` holds. Mutable, as a host's registers are read through its runner (`HostRegisters`).
    fn load(&mut self, register: Register) -> Value;

    /// Stores `value` in `register`.
    fn store(&mut self, register: Register, value: Value);

    /// The value a word written under `fact` stands for.
    fn value_of(&self, fact: Self::Fact, word: u64) -> Value;
}

/// `Frame::read` over any slot file: the tagged word of `register`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn slot_read<F: Slots>(frame: &mut F, register: Register) -> u64 {
    SlotLens(register).get(frame).to_bits()
}

/// `Frame::write` over any slot file: `word`, under `fact`, is stored in `register`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn slot_write<F: Slots>(frame: &mut F, register: Register, word: u64, fact: F::Fact) {
    let value = frame.value_of(fact, word);
    SlotLens(register).put(frame, value);
}

/// `Frame::define_this` over any slot file: the activation's `this` word is defined into `destination`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn slot_define_this<F: Slots>(frame: &mut F, destination: Register, this: u64) {
    SlotLens(destination).put(frame, Value::from_bits(this));
}

/// The register `SlotLens(register)` names, as a lens from any slot file to its `Value`: `get` loads it and `put`
/// stores it, so a write is the frame's own `store`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotLens(pub Register);

impl<F: Slots> Lens<F, Value> for SlotLens {
    fn get(&self, frame: &mut F) -> Value {
        frame.load(self.0)
    }

    fn put(&self, frame: &mut F, value: Value) {
        frame.store(self.0, value);
    }
}

#[cfg(test)]
#[path = "slots/tests.rs"]
mod tests;
