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
