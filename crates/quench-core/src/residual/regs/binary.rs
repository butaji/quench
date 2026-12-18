//! The binary opcodes: one per operator (`bin_ops`), each a row over its operands, the inline path
//! of the operator with its row as the fallback. The loop's arm for an opcode is `bin::<O>`, so the
//! operator is a constant of that arm.

use super::run::{Cursor, binop_cold, read, write};
use super::{Ins, Opnd, Reg};
use crate::residual::exec::{Flow, Program, State};
use crate::residual::row::{Binary, binary_inline};

/// The operands of a binary instruction: its row (the fallback), destination and operands.
#[derive(Clone, Copy)]
pub struct BinArgs {
    pub row: u16,
    pub dst: Reg,
    pub a: Opnd,
    pub b: Opnd,
}

/// A binary operator, as the marker a binary instruction's arm is specialized on: `bin::<O>` in the
/// loop reads `O::OP` as a constant.
pub trait Operator {
    const OP: Binary;
}

/// One opcode per binary operator: the operator markers (`op::X`), and the mapping between an
/// operator and its instruction, written once here.
macro_rules! bin_ops {
    ($($var:ident),* $(,)?) => {
        pub mod op {
            $(
                pub struct $var;
                impl super::Operator for $var {
                    const OP: super::Binary = super::Binary::$var;
                }
            )*
        }

        impl Ins {
            /// The instruction of operator `op` on `args`.
            #[must_use]
            pub fn bin(op: Binary, args: BinArgs) -> Ins {
                match op {
                    $(Binary::$var => Ins::$var(args),)*
                }
            }

            /// The operator and operands of a binary instruction.
            #[must_use]
            pub fn as_bin(&self) -> Option<(Binary, BinArgs)> {
                match *self {
                    $(Ins::$var(args) => Some((Binary::$var, args)),)*
                    _ => None,
                }
            }

            /// The operands of a binary instruction, for the code's operands to be rewritten in place.
            pub fn bin_args_mut(&mut self) -> Option<&mut BinArgs> {
                match self {
                    $(Ins::$var(args) => Some(args),)*
                    _ => None,
                }
            }
        }
    };
}
bin_ops!(Add, Sub, Mul, Lt, Le, Eq);

/// A binary instruction of operator `O`: its inline path, else the cold path. `O::OP` is a constant
/// of the arm, so the inline path has no operator dispatch.
#[inline(always)]
pub fn bin<O: Operator>(prog: &Program, st: &mut State, cur: &Cursor, args: BinArgs) -> Result<(), Flow> {
    let (x, y) = (read(&st.stack, cur.base, args.a), read(&st.stack, cur.base, args.b));
    let v = match binary_inline(O::OP, x, y) {
        Some(v) => v,
        None => binop_cold(prog, cur.code, st, O::OP, args.row, x, y)?,
    };
    write(&mut st.stack, cur.base, args.dst, v);
    Ok(())
}

