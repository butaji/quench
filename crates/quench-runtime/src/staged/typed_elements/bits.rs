//! Private one-based Boolean sequences. A zeroed backing denotes the
//! uniform initial value. Each bit records a difference from that value.
use super::{Region, Stage};
use crate::staged::wasm::Width;
use crate::wasm::integer::I64BinaryOperator as Binary;

#[derive(Clone, Copy, Debug)]
pub struct Bits {
    initial: bool,
}

struct Bit<W> {
    address: W,
    byte: W,
    mask: W,
}

impl<W: Copy> Bit<W> {
    fn at<S: Stage<Word = W>>(s: &mut S, base: W, index: W) -> Self {
        let index = s.add_imm(index, u64::MAX);
        let offset = s.shr_imm(index, u64::from(u8::BITS.trailing_zeros()));
        let address = s.add(base, offset);
        let byte = s.load_u8(Region::Elements.mutable(), address, 0);
        let shift = s.and_imm(index, u64::from(u8::BITS - 1));
        let one = s.constant(1);
        let mask = s.operate(Binary::ShiftLeft, Width::I64, one, shift);
        Self {
            address,
            byte,
            mask,
        }
    }
}

impl Bits {
    pub(in crate::staged) fn new(initial: bool) -> Self {
        Self { initial }
    }

    pub(in crate::staged) fn read<S: Stage>(
        self,
        s: &mut S,
        base: S::Word,
        index: S::Word,
    ) -> S::Word {
        let bit = Bit::at(s, base, index);
        let masked = s.and(bit.byte, bit.mask);
        let same = s.eq_imm(masked, 0u64);
        let initial = s.constant(self.initial as u64);
        let changed = s.constant(!self.initial as u64);
        s.select(same, initial, changed)
    }

    pub(in crate::staged) fn write<S: Stage>(
        self,
        s: &mut S,
        base: S::Word,
        index: S::Word,
        value: S::Cond,
    ) -> S::Word {
        let bit = Bit::at(s, base, index);
        let set = s.or(bit.byte, bit.mask);
        let clear = s.sub(set, bit.mask);
        let changed = if self.initial { s.not(value) } else { value };
        let byte = s.select(changed, set, clear);
        s.store_u8(Region::Elements.mutable(), bit.address, 0, byte);
        byte
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::staged::Concrete;

    #[test]
    fn one_based_offsets_preserve_neighbors_and_both_initial_values() {
        let mut stage = Concrete::new(core::ptr::null());
        for initial in [true, false] {
            let bits = Bits::new(initial);
            let mut bytes = [0u8; 625];
            let base = bytes.as_mut_ptr() as u64;
            let mut expected = [initial; 5000];
            for index in [1, 2, 8, 9, 4999, 5000, 9, 1, 8, 5000] {
                let value = &mut expected[index - 1];
                *value = !*value;
                bits.write(&mut stage, base, index as u64, *value);
                bits.write(&mut stage, base, index as u64, *value);
                for (offset, &flag) in expected.iter().enumerate() {
                    assert_eq!(bits.read(&mut stage, base, offset as u64 + 1), flag as u64);
                }
            }
        }
    }
}
