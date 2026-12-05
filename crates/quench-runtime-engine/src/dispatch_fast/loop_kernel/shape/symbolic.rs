//! The symbolic values of a kernel's passes over its body: what each register holds in terms of
//! the body's nodes, inductions and recurrences, and the start values the two passes begin from.
use super::*;

/// A value during the symbolic passes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sym {
    Node(u16),
    Phi(u16),
    Const(f64),
    Affine(u16, i32),
    /// An induction stepped by an unwritten register (`Stride::Register`).
    Strided(u16, u16, bool),
    /// A captured binding's value (a `LoadCapture` immediate): the body runs no code that
    /// could assign it.
    Capture(u32),
    /// A field of an unwritten register, by atom: read once at entry, which holds only for an
    /// array's or a string's `length` (`Scalar::Length`).
    Field(u16, u32),
    /// A register written on one path of the body only, read past that path: its value there is
    /// the register's on the other path, which no column holds.
    Poison,
}

/// A symbolic pass's operation, before lowering.
#[derive(Clone, Copy, Debug, PartialEq)] // AUDIT(TOD-2539 #49) open work order (do it, then delete this comment; never delete it unfixed): Replace SymOp with the one number-op type derived from staged BinaryClass; delete its converter to and from NodeOp.
pub(super) enum SymOp {
    Arith(NumberArithmetic),
    Bits(NumberBitwise),
    Load { base: u16, index: (u16, i32) },
    Iota { index: (u16, i32) },
    Cmp(NumberRelation),
}

/// Pass 1's start values: every register as its own start value.
fn identity(registers: usize) -> Vec<Sym> {
    (0..registers as u16)
        .map(|register| Sym::Affine(register, 0))
        .collect()
}

/// Pass 1 of `Shape::of`: every register as its own start value, which finds the inductions
/// the body's `passes` (each from its start index) make.
pub(super) fn inductions_of(
    passes: [(&[WideInstruction], usize); 2],
    constants: &[Value],
    written: &[bool],
) -> Option<Vec<bool>> {
    let all = vec![true; written.len()];
    let mut first = Graph::new(constants, &all, written);
    let mut file = identity(written.len());
    for (body, start) in passes {
        first.pass(body, start, &mut file)?;
    }
    Some(inductions_found(&file, written))
}

/// Pass 2's start values: a register the body writes and no induction holds starts as a
/// recurrence (`Phi`); every other one as its own start value.
pub(super) fn recurrence_starts(written: &[bool], induction: &[bool]) -> Vec<Sym> {
    identity(written.len())
        .into_iter()
        .enumerate()
        .map(|(register, sym)| {
            if written[register] && !induction[register] {
                Sym::Phi(register as u16)
            } else {
                sym
            }
        })
        .collect()
}

/// Which registers pass 1 found inductions: written, and their value at the end is the register
/// itself plus a step (`i += 1`, `i -= h`).
fn inductions_found(file: &[Sym], written: &[bool]) -> Vec<bool> {
    (0..file.len())
        .map(|register| {
            written[register]
                && match file[register] {
                    Sym::Affine(r, step) => usize::from(r) == register && step != 0,
                    Sym::Strided(r, _, _) => usize::from(r) == register,
                    _ => false,
                }
        })
        .collect()
}

/// An affine value plus or minus an integer constant, as the staged int32 row computes it: the
/// row's checked result stays affine, and an overflowing one leaves the form.
pub(super) fn shifted(kind: SymOp, a: Sym, b: Sym) -> Option<Sym> {
    let integer = |sym: Sym| match sym {
        Sym::Const(value) if value.fract() == 0.0 && value.abs() <= MAX_AFFINE_STEP => {
            Some(value as i32)
        }
        _ => None,
    };
    let (register, offset, other, operation) = match (kind, a, b) {
        (SymOp::Arith(operation @ NumberArithmetic::Add), Sym::Affine(register, offset), other)
        | (SymOp::Arith(operation @ NumberArithmetic::Add), other, Sym::Affine(register, offset)) => {
            (register, offset, other, operation)
        }
        (
            SymOp::Arith(operation @ NumberArithmetic::Subtract),
            Sym::Affine(register, offset),
            other,
        ) => (register, offset, other, operation),
        _ => return None,
    };
    let mut stage = quench_runtime::staged::Concrete::new(std::ptr::null());
    let (word, overflowed) = quench_runtime::staged::NumericStage::int_arithmetic(
        &mut stage,
        operation,
        u64::from(offset as u32),
        u64::from(integer(other)? as u32),
    );
    (!overflowed).then(|| Sym::Affine(register, word as u32 as i32))
}

/// The relation with its operands swapped.
pub(super) fn flipped(relation: NumberRelation) -> Option<NumberRelation> {
    Some(match relation {
        NumberRelation::LessThan => NumberRelation::GreaterThan,
        NumberRelation::LessEqual => NumberRelation::GreaterEqual,
        NumberRelation::GreaterThan => NumberRelation::LessThan,
        NumberRelation::GreaterEqual => NumberRelation::LessEqual,
        _ => return None,
    })
}
