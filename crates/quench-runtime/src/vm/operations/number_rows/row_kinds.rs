//! The b-jit row kind of each Number operation, beside the operation tables (`number_rows.rs`).

/// Each Number operation's b-jit row kind, by its code's name in `quench_bjit::numeric::library`:
/// the stencils' supernode rules read the code, the engine's region decoder the `Kind` it names.
#[macro_export]
#[doc(hidden)]
macro_rules! number_row_kinds {
    ($consumer:ident) => {
        $consumer! {
            NumberRelation {
                Equal EQ, NotEqual NE, LessThan LT, LessEqual LE, GreaterThan GT, GreaterEqual GE
            }
            NumberArithmetic { Add ADD, Subtract SUB, Multiply MUL, Divide DIV }
            NumberBitwise {
                And AND, Or OR, Xor XOR, ShiftLeft SHL, ShiftRight SHR, ShiftRightUnsigned USHR
            }
        }
    };
}
#[allow(unused_imports)]
pub(crate) use number_row_kinds;
