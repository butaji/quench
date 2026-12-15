//! Check the physical boundary of the generated row constructors.
use crate::bytecode::{Atom, Emit, Op, Pc, Register};

#[derive(Default)]
struct Capture(Option<(Op, [u16; 3], u32)>);

impl Emit for Capture {
    fn emit_op(&mut self, op: Op, a: Register, b: Register, c: Register, imm: u32) -> Pc {
        self.0 = Some((op, [a.raw(), b.raw(), c.raw()], imm));
        Pc::from(0usize)
    }
}

#[test]
fn strictness_preserves_all_registers_and_the_full_atom() {
    let mut code = Capture::default();
    let [value, base, key] = [11, 23, 47].map(Register::from_raw);
    let atom = Atom::from_raw(0x10023);
    for strict in [false, true] {
        code.emit_set_index(value, base, key, strict);
        assert_eq!(
            code.0,
            Some((Op::SetIndex, [11, 23, 47], u32::from(strict)))
        );
        code.emit_delete(value, base, key, strict);
        assert_eq!(code.0, Some((Op::Delete, [11, 23, 47], u32::from(strict))));
        code.emit_store_resolved_name(value, base, strict, atom);
        assert_eq!(
            code.0,
            Some((
                Op::StoreResolvedName,
                [11, 23, u16::from(strict)],
                atom.raw()
            ))
        );
    }
}

#[test]
fn array_flags_are_independent_of_each_other_and_length() {
    let mut code = Capture::default();
    for first in [false, true] {
        for second in [false, true] {
            code.emit_make_array(Register::from_raw(5), first, second, 70000);
            assert_eq!(
                code.0,
                Some((
                    Op::MakeArray,
                    [5, u16::from(first), u16::from(second)],
                    70000
                ))
            );
        }
    }
}
