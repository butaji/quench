//! The slot file a concrete frame reads and writes its registers through. A frame that keeps each register as a
//! `Value` implements `Slots`, and its `Frame<Concrete>` reads, writes and defines `this` through the functions
//! below, written once, rather than by a hand body per frame.

use crate::bytecode::Register;
use crate::value::Value;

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
#[inline(always)]
pub fn slot_read<F: Slots>(frame: &mut F, register: Register) -> u64 {
    frame.load(register).to_bits()
}

/// `Frame::write` over any slot file: `word`, under `fact`, is stored in `register`.
#[inline(always)]
pub fn slot_write<F: Slots>(frame: &mut F, register: Register, word: u64, fact: F::Fact) {
    let value = frame.value_of(fact, word);
    frame.store(register, value);
}

/// `Frame::define_this` over any slot file: the activation's `this` word is defined into `destination`.
#[inline(always)]
pub fn slot_define_this<F: Slots>(frame: &mut F, destination: Register, this: u64) {
    frame.store(destination, Value::from_bits(this));
}

#[cfg(test)]
mod tests {
    use super::*;
    use quench_rows::optics::assert_lens_laws;

    /// A slot file of `Value`s. `TestFrame` keeps words and holds heap references, so it is neither `Clone` nor `Eq`
    /// and cannot be a lens's state; this stands in for it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Values(Vec<Value>);

    impl Slots for Values {
        type Fact = ();

        fn load(&mut self, register: Register) -> Value {
            self.0[usize::from(register)]
        }

        fn store(&mut self, register: Register, value: Value) {
            self.0[usize::from(register)] = value;
        }

        fn value_of(&self, _: (), word: u64) -> Value {
            Value::from_bits(word)
        }
    }

    fn frame(words: [u64; 3]) -> Values {
        Values(words.map(Value::from_bits).to_vec())
    }

}
