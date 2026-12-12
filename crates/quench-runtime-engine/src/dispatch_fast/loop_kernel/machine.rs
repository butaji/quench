//! The scalar pass over any set of recurrences (`Machine`): the nodes that read a value an
//! earlier iteration computed, in body order, as steps over a small register file, then
//! every recurrence's next value at once (`p = q; q = r` reads the old `q`).
//!
//! An operand is a register (the recurrences, the scalars the steps read, the steps'
//! results) or an element of the chunk's row (a column computed before the pass), so a step
//! reads either with one select and one load.
use super::recur::{Code, read_later};
use super::run::CHUNK;
use super::shape::{Arg, Shape};
use crate::ext_traits::*;

use quench_runtime::vm::operations::NumberRelation;

/// Registers of a machine's file.
const REGISTERS: usize = 64;
/// Compact register file capacity for `reg_only` kernels.
const SMALL_REGISTERS: usize = 16;
/// Recurrences a machine carries.
const MAX_RECURRENCES: usize = 16;
/// The recurrence block of a machine with few recurrences.
const SMALL_BLOCK: usize = 4;

mod reg;
use reg::{RegBailout, RegStep, try_reg_only};

/// The registers `count` recurrences hold.
fn block(count: usize) -> usize {
    if count <= SMALL_BLOCK {
        SMALL_BLOCK
    } else {
        MAX_RECURRENCES
    }
}

/// An operand naming a register (its low bits) rather than a row element offset.
const REGISTER: u32 = 1 << 31;

#[derive(Clone, Copy)]
struct Step {
    /// The operator and operand forms (`kind`).
    kind: Kind,
    /// The operator, for the general form.
    code: Code,
    /// A register index or a row offset, as the kind says.
    a: u32,
    b: u32,
    register: u8,
    /// The step's column (or the dump column when no later reader needs it).
    out: u32,
}

/// A step's operator and operand forms, one value of a flat match: an arithmetic operator
/// (`ARITH_FORMS` apart) with each operand a register or a row element; any bitwise operator
/// takes the general form, which tests the operands' forms.
#[derive(Clone, Copy)]
struct Kind(u8);

/// Forms per arithmetic operator: whether `a`, then `b`, is a register.
const ARITH_FORMS: u8 = 4;
const GENERAL: u8 = 4 * ARITH_FORMS;

/// The operator indices of `kind`'s arithmetic forms.
const OP_ADD: u8 = 0;
const OP_SUBTRACT: u8 = 1;
const OP_MULTIPLY: u8 = 2;
const OP_DIVIDE: u8 = 3;
/// The weight of operand `a` being a register in a form's index.
const REGISTER_A_FORM: u8 = 2;
/// One slot per node id a byte can name: the register each computed node's step holds.
const NODE_REGISTER_SLOTS: usize = 256;

fn kind(code: Code, a: u32, b: u32) -> Kind {
    let forms = u8::from(a & REGISTER != 0) * REGISTER_A_FORM + u8::from(b & REGISTER != 0);
    let op = match code {
        Code::Add => OP_ADD,
        Code::Subtract => OP_SUBTRACT,
        Code::Multiply => OP_MULTIPLY,
        Code::Divide => OP_DIVIDE,
        _ => return Kind(GENERAL + forms),
    };
    Kind(op * ARITH_FORMS + forms)
}

#[derive(Clone, Copy)]
struct MachineBailout {
    relation: NumberRelation,
    a: u32,
    b: u32,
}

pub struct Machine {
    pub steps: Vec<Step>,
    /// (register, scalar slot) for each scalar a step reads.
    pub scalars: Vec<(u8, u8)>,
    /// Each recurrence's value at the iteration's end.
    pub finals: Vec<u32>,
    bailouts: Vec<MachineBailout>,
    reg_steps: Vec<RegStep>,
    reg_finals: [u8; SMALL_BLOCK],
    reg_bailouts: Vec<RegBailout>,
    reg_only: bool,
}

/// The next free register of a machine's file, taken from `next`.
fn take(next: &mut usize) -> Option<u8> {
    *next += 1;
    u8::try_from(*next - 1)
        .ok()
        .filter(|&r| usize::from(r) < REGISTERS)
}

/// An operand of a step or a final value: a register (a recurrence, a scalar, or a computed
/// node's step), or a row element. A scalar not yet read takes the next register into `scalars`.
fn operand_of(
    shape: &Shape,
    arg: Arg,
    next: &mut usize,
    registers: &[u8; NODE_REGISTER_SLOTS],
    scalars: &mut Vec<(u8, u8)>,
) -> Option<u32> {
    Some(match arg {
        Arg::Phi(phi) => REGISTER | u32::from(phi),
        Arg::Col(n) if shape.nodes[usize::from(n)].seq => {
            REGISTER | u32::from(*registers.get(usize::from(n)).filter(|&&r| r != u8::MAX)?)
        }
        Arg::Col(n) => u32::try_from(usize::from(n) * CHUNK).ok()?,
        Arg::Scalar(slot) => {
            REGISTER
                | u32::from(match scalars.iter().find(|&&(_, s)| s == slot) {
                    Some(&(register, _)) => register,
                    None => {
                        let register = take(next)?;
                        scalars.push((register, slot));
                        register
                    }
                })
        }
        Arg::Affine(_) => return None,
    })
}

/// The column a step's result lands in: its node's own column where a later reader needs it, else
/// the dump.
fn out_column(shape: &Shape, side: &[u16], id: u16, dump: u32) -> Option<u32> {
    if read_later(shape, side, id) {
        u32::try_from(usize::from(id) * CHUNK).ok()
    } else {
        Some(dump)
    }
}

/// The operands of the recurrences' final values, read at the iteration's end.
fn finals_of(
    shape: &Shape,
    next: &mut usize,
    registers: &[u8; NODE_REGISTER_SLOTS],
    scalars: &mut Vec<(u8, u8)>,
) -> Option<Vec<u32>> {
    shape
        .phis
        .iter()
        .map(|&(_, arg)| operand_of(shape, arg, next, registers, scalars))
        .collect()
}

/// Lowers shape bailouts to machine operands, allocating scalar registers as needed.
fn bailouts_of(
    shape: &Shape,
    next: &mut usize,
    registers: &[u8; NODE_REGISTER_SLOTS],
    scalars: &mut Vec<(u8, u8)>,
) -> Option<Vec<MachineBailout>> {
    shape
        .bailouts
        .iter()
        .map(|bailout| {
            Some(MachineBailout {
                relation: bailout.relation,
                a: operand_of(shape, bailout.a, next, registers, scalars)?,
                b: operand_of(shape, bailout.b, next, registers, scalars)?,
            })
        })
        .collect()
}

/// Builds `steps` for all non-`side` sequential nodes.
fn build_steps(
    shape: &Shape,
    side: &[u16],
    (next, registers, scalars): (&mut usize, &mut [u8; NODE_REGISTER_SLOTS], &mut Vec<(u8, u8)>),
    dump: u32,
) -> Option<Vec<Step>> {
    let mut steps = Vec::with_capacity(shape.seq.len());
    for &id in shape.seq.iter().filter(|id| !side.contains(id)) {
        let node = shape.nodes[usize::from(id)];
        let a = operand_of(shape, node.a, next, registers, scalars)?;
        let b = operand_of(shape, node.b, next, registers, scalars)?;
        let register = take(next)?;
        *registers.get_mut(usize::from(id))? = register;
        let out = out_column(shape, side, id, dump)?;
        let code = Code::of(node.op, true);
        steps.push(Step {
            kind: kind(code, a, b),
            code,
            a: a & !REGISTER,
            b: b & !REGISTER,
            register,
            out,
        });
    }
    Some(steps)
}

#[quench_macros::ext(MachineOps1)]
impl Machine {
    /// The machine running the scalar pass's nodes but `side`'s.
    pub(crate) fn of(shape: &Shape, side: &[u16]) -> Option<Self> {
        let count = shape.phis.len();
        if count > MAX_RECURRENCES {
            return None;
        }
        let dump = u32::try_from(shape.nodes.len() * CHUNK).ok()?;
        let mut next = block(count);
        let mut registers = [u8::MAX; NODE_REGISTER_SLOTS];
        let mut scalars: Vec<(u8, u8)> = Vec::new();
        let steps = build_steps(shape, side, (&mut next, &mut registers, &mut scalars), dump)?;
        let finals = finals_of(shape, &mut next, &registers, &mut scalars)?;
        let bailouts = bailouts_of(shape, &mut next, &registers, &mut scalars)?;
        let (reg_only, reg_steps, reg_finals, reg_bailouts) =
            match try_reg_only(shape, side, &steps, (&finals, &bailouts, &scalars, dump), (next, count)) {
                Some((rs, rf, rb)) => (true, rs, rf, rb),
                None => (false, Vec::new(), [0; SMALL_BLOCK], Vec::new()),
            };
        Some(Self {
            steps,
            scalars,
            finals,
            bailouts,
            reg_steps,
            reg_finals,
            reg_bailouts,
            reg_only,
        })
    }

    pub(crate) fn is_reg_only(&self) -> bool {
        self.reg_only
    }

    /// Whether a step is a bitwise operator.
    pub(crate) fn has_bitwise(&self) -> bool {
        self.steps
            .iter()
            .any(|step| matches!(step.code, Code::Bits { .. }))
    }

    /// Columns past the nodes' this machine uses: the dump.
    pub(crate) fn columns(&self) -> usize {
        1
    }

    pub(crate) fn run(&self, phis: &mut [f64], scalars: &[f64], scratch: &mut [f64], len: usize) -> usize {
        if self.reg_only {
            return self.run_reg(phis, scalars, len);
        }
        self.run_general(phis, scalars, scratch, len)
    }

    fn run_general(&self, phis: &mut [f64], scalars: &[f64], scratch: &mut [f64], len: usize) -> usize {
        let mut file = [0.0f64; REGISTERS];
        let count = phis.len();
        file[..count].copy_from_slice(phis);
        for &(register, slot) in &self.scalars {
            file[usize::from(register)] = scalars[usize::from(slot)];
        }
        let base = scratch.as_mut_ptr();
        let registers = file.as_mut_ptr();
        let mut next = [0.0f64; MAX_RECURRENCES];
        for k in 0..len {
            // SAFETY: register/row indices are validated by `Machine::of` and `len <= CHUNK`.
            unsafe {
                let row = base.add(k);
                for step in &self.steps {
                    step.run(registers, row);
                }
                if !self.bailouts.is_empty() && self.bailout_triggered(registers, row) {
                    phis.copy_from_slice(&file[..count]);
                    return k;
                }
                self.advance_general(registers, row, &mut next, count);
            }
        }
        phis.copy_from_slice(&file[..count]);
        len
    }

    /// # Safety
    /// Caller guarantees `registers` and `row` cover `Machine`'s validated indices.
    unsafe fn advance_general(&self, registers: *mut f64, row: *mut f64, next: &mut [f64; MAX_RECURRENCES], count: usize) {
        // SAFETY: indices validated by `Machine::of`.
        unsafe {
            for (slot, &operand) in next.iter_mut().zip(&self.finals) {
                let index = (operand & !REGISTER) as usize;
                *slot = if operand & REGISTER != 0 { *registers.add(index) } else { *row.add(index) };
            }
            let copy_count = if block(count) == SMALL_BLOCK { SMALL_BLOCK } else { MAX_RECURRENCES };
            std::ptr::copy_nonoverlapping(next.as_ptr(), registers, copy_count);
        }
    }

    /// # Safety
    /// Caller guarantees `registers` and `row` cover `Machine`'s validated indices.
    unsafe fn bailout_triggered(&self, registers: *mut f64, row: *mut f64) -> bool {
        let read = |op: u32| unsafe {
            let idx = (op & !REGISTER) as usize;
            if op & REGISTER != 0 { *registers.add(idx) } else { *row.add(idx) }
        };
        self.bailouts
            .iter()
            .any(|b| super::run::compare_bool(b.relation, read(b.a), read(b.b)))
    }
}

impl Step {
    /// # Safety
    /// As `Machine::run`'s loop.
    #[inline(always)]
    unsafe fn run(&self, registers: *mut f64, row: *mut f64) {
        macro_rules! operand {
            ($register:expr, $index:expr) => {
                // SAFETY: the caller's contract.
                unsafe {
                    if $register {
                        *registers.add($index as usize)
                    } else {
                        *row.add($index as usize)
                    }
                }
            };
        }
        macro_rules! forms {
            ($($kind:literal => $f:tt, $a:literal, $b:literal;)*) => {
                match self.kind.0 {
                    $($kind => $f(operand!($a, self.a), operand!($b, self.b)),)*
                    forms => self.code.apply(operand!(forms & 2 != 0, self.a), operand!(forms & 1 != 0, self.b)),
                }
            };
        }
        let add = |x: f64, y: f64| x + y;
        let subtract = |x: f64, y: f64| x - y;
        let multiply = |x: f64, y: f64| x * y;
        let divide = |x: f64, y: f64| x / y;
        let value = forms! {
            0 => add, false, false; 1 => add, false, true; 2 => add, true, false; 3 => add, true, true;
            4 => subtract, false, false; 5 => subtract, false, true; 6 => subtract, true, false; 7 => subtract, true, true;
            8 => multiply, false, false; 9 => multiply, false, true; 10 => multiply, true, false; 11 => multiply, true, true;
            12 => divide, false, false; 13 => divide, false, true; 14 => divide, true, false; 15 => divide, true, true;
        };
        // SAFETY: the caller's contract.
        unsafe {
            *registers.add(usize::from(self.register)) = value;
            *row.add(self.out as usize) = value;
        }
    }
}
