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
            self.0[register.index()]
        }

        fn store(&mut self, register: Register, value: Value) {
            self.0[register.index()] = value;
        }

        fn value_of(&self, _: (), word: u64) -> Value {
            Value::from_bits(word)
        }
    }

    fn frame(words: [u64; 3]) -> Values {
        Values(words.map(Value::from_bits).to_vec())
    }

    #[test]
    fn composed_slot_operations_preserve_words_and_unrelated_registers() {
        let source = Register::from_raw(0);
        let destination = Register::from_raw(2);
        for word in [0, (-0.0f64).to_bits(), Value::UNDEFINED.to_bits(), u64::MAX] {
            let mut slots = frame([1, 2, 3]);
            slot_define_this(&mut slots, source, word);
            let read = slot_read(&mut slots, source);
            slot_write(&mut slots, destination, read, ());
            assert_eq!(slots, frame([word, 2, word]));
        }
    }

    #[test]
    fn a_slot_lens_satisfies_the_lens_laws_over_a_slot_file() {
        let samples = [
            (frame([1, 2, 3]), Value::from_bits(7)),
            (frame([4, 5, 6]), Value::from_bits(0)),
            (frame([7, 8, 9]), Value::from_bits(2)),
        ];
        assert_lens_laws(&SlotLens(Register::from_raw(1)), &samples);
    }

    #[test]
    fn a_slot_lens_focuses_only_its_register() {
        let mut slots = frame([1, 2, 3]);
        SlotLens(Register::from_raw(1)).put(&mut slots, Value::from_bits(9));
        assert_eq!(slots, frame([1, 9, 3]));
        assert_eq!(SlotLens(Register::from_raw(1)).get(&mut slots), Value::from_bits(9));
    }
}
