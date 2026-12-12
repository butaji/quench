//! Compact register-only execution path (`RegStep`) for small numeric recurrence loops.
use super::*;

const OP_MASK: u8 = 0x03;
const FLAG_A_ACC: u8 = 0x10;
const FLAG_B_ACC: u8 = 0x20;
const FLAG_STORE: u8 = 0x40;
const UNROLL: usize = 8;
const STEP_GAP: usize = 2;

#[derive(Clone, Copy)]
pub(crate) struct RegStep {
    pub(super) op: u8,
    pub(super) a: u8,
    pub(super) b: u8,
    pub(super) dst: u8,
}

#[derive(Clone, Copy)]
pub(crate) struct RegBailout {
    pub(super) relation: NumberRelation,
    pub(super) a: u8,
    pub(super) b: u8,
    pub(super) a_acc: bool,
    pub(super) b_acc: bool,
}

/// Builds compact register-only tables when all steps, finals, and bailouts stay in `<= 16` registers.
pub(super) fn try_reg_only(
    shape: &Shape,
    side: &[u16],
    steps: &[Step],
    (finals, bailouts, scalars, dump): (&[u32], &[MachineBailout], &[(u8, u8)], u32),
    (next, count): (usize, usize),
) -> Option<(Vec<RegStep>, [u8; SMALL_BLOCK], Vec<RegBailout>)> {
    if !side.is_empty()
        || !shape.stores.is_empty()
        || count > SMALL_BLOCK
        || next > SMALL_REGISTERS
        || scalars.iter().any(|&(r, _)| usize::from(r) >= SMALL_REGISTERS)
        || shape.temps.iter().any(|&(_, arg)| matches!(arg, Arg::Col(_)))
    {
        return None;
    }
    let mut reg_steps = lower_reg_steps(steps, dump)?;
    let reg_finals = lower_reg_finals(finals, count)?;
    let mut reg_bailouts = lower_reg_bailouts(bailouts)?;
    mark_acc_inputs(&mut reg_steps, &mut reg_bailouts);
    mark_acc_stores(&mut reg_steps, &reg_finals, count, &reg_bailouts);
    Some((reg_steps, reg_finals, reg_bailouts))
}

fn mark_acc_inputs(steps: &mut [RegStep], bailouts: &mut [RegBailout]) {
    for i in 1..steps.len() {
        let prev = steps[i - 1].dst;
        if steps[i].a == prev {
            steps[i].op |= FLAG_A_ACC;
        }
        if steps[i].b == prev {
            steps[i].op |= FLAG_B_ACC;
        }
    }
    if bailouts.len() == 1
        && let Some(last) = steps.last()
    {
        bailouts[0].a_acc = bailouts[0].a == last.dst;
        bailouts[0].b_acc = bailouts[0].b == last.dst;
    }
}

fn mark_acc_stores(
    steps: &mut [RegStep],
    finals: &[u8; SMALL_BLOCK],
    count: usize,
    bailouts: &[RegBailout],
) {
    for i in 0..steps.len() {
        let dst = steps[i].dst;
        let later = steps
            .get(i + STEP_GAP..)
            .is_some_and(|rest| rest.iter().any(|s| s.a == dst || s.b == dst));
        let final_read = finals[..count].contains(&dst);
        let bailout_read = bailouts
            .iter()
            .any(|b| (!b.a_acc && b.a == dst) || (!b.b_acc && b.b == dst));
        if later || final_read || bailout_read {
            steps[i].op |= FLAG_STORE;
        }
    }
}

fn lower_reg_steps(steps: &[Step], dump: u32) -> Option<Vec<RegStep>> {
    steps
        .iter()
        .map(|step| {
            let arith_op = match step.code {
                Code::Add => OP_ADD,
                Code::Subtract => OP_SUBTRACT,
                Code::Multiply => OP_MULTIPLY,
                Code::Divide => OP_DIVIDE,
                _ => return None,
            };
            (step.kind.0 == arith_op * ARITH_FORMS + REGISTER_A_FORM + 1
                && step.out == dump
                && usize::from(step.a as u8) < SMALL_REGISTERS
                && usize::from(step.b as u8) < SMALL_REGISTERS
                && usize::from(step.register) < SMALL_REGISTERS)
                .then_some(RegStep {
                    op: arith_op,
                    a: step.a as u8,
                    b: step.b as u8,
                    dst: step.register,
                })
        })
        .collect()
}

fn lower_reg_finals(finals: &[u32], count: usize) -> Option<[u8; SMALL_BLOCK]> {
    let mut out: [u8; SMALL_BLOCK] = std::array::from_fn(|i| i as u8);
    for (slot, &op) in finals[..count].iter().enumerate() {
        let idx = (op & !REGISTER) as usize;
        if op & REGISTER == 0 || idx >= SMALL_REGISTERS {
            return None;
        }
        out[slot] = idx as u8;
    }
    Some(out)
}

fn lower_reg_bailouts(bailouts: &[MachineBailout]) -> Option<Vec<RegBailout>> {
    bailouts
        .iter()
        .map(|b| {
            let a = (b.a & !REGISTER) as usize;
            let rhs = (b.b & !REGISTER) as usize;
            (b.a & REGISTER != 0
                && b.b & REGISTER != 0
                && a < SMALL_REGISTERS
                && rhs < SMALL_REGISTERS)
                .then_some(RegBailout {
                    relation: b.relation,
                    a: a as u8,
                    b: rhs as u8,
                    a_acc: false,
                    b_acc: false,
                })
        })
        .collect()
}

/// # Safety
/// Caller guarantees `regs` covers `0..SMALL_REGISTERS`.
#[inline]
unsafe fn exec_one(regs: *mut f64, acc: f64, s: RegStep) -> f64 {
    let f = s.op;
    // SAFETY: validated at construction in `lower_reg_steps`.
    let a = if f & FLAG_A_ACC != 0 { acc } else { unsafe { *regs.add(usize::from(s.a)) } };
    // SAFETY: validated at construction in `lower_reg_steps`.
    let b = if f & FLAG_B_ACC != 0 { acc } else { unsafe { *regs.add(usize::from(s.b)) } };
    let v = match f & OP_MASK {
        OP_ADD => a + b,
        OP_SUBTRACT => a - b,
        OP_MULTIPLY => a * b,
        _ => a / b,
    };
    if f & FLAG_STORE != 0 {
        // SAFETY: validated at construction in `lower_reg_steps`.
        unsafe { *regs.add(usize::from(s.dst)) = v };
    }
    v
}

/// # Safety
/// Caller guarantees `regs` covers `0..SMALL_REGISTERS`.
#[inline]
unsafe fn exec_steps(regs: *mut f64, steps: &[RegStep]) -> f64 {
    let n = steps.len();
    let mut acc = 0.0f64;
    let mut i = 0;
    while i + UNROLL <= n {
        for off in 0..UNROLL {
            // SAFETY: `i + off < n`, and each step's registers were validated `< SMALL_REGISTERS`.
            acc = unsafe { exec_one(regs, acc, *steps.get_unchecked(i + off)) };
        }
        i += UNROLL;
    }
    while i < n {
        // SAFETY: `i < n`.
        acc = unsafe { exec_one(regs, acc, *steps.get_unchecked(i)) };
        i += 1;
    }
    acc
}

/// # Safety
/// Caller guarantees `regs` covers `0..SMALL_BLOCK` and `phis.len() <= SMALL_BLOCK`.
#[inline]
unsafe fn copy_phis_in(regs: *mut f64, phis: &[f64]) {
    for i in 0..phis.len().min(SMALL_BLOCK) {
        // SAFETY: `i < phis.len() <= SMALL_BLOCK`.
        unsafe { *regs.add(i) = *phis.get_unchecked(i) };
    }
}

/// # Safety
/// Caller guarantees `regs` covers `0..SMALL_BLOCK` and `phis.len() <= SMALL_BLOCK`.
#[inline]
unsafe fn copy_phis_out(phis: &mut [f64], regs: *const f64) {
    for i in 0..phis.len().min(SMALL_BLOCK) {
        // SAFETY: `i < phis.len() <= SMALL_BLOCK`.
        unsafe { *phis.get_unchecked_mut(i) = *regs.add(i) };
    }
}

/// # Safety
/// Caller guarantees `regs` covers `0..SMALL_REGISTERS`.
#[inline]
unsafe fn rotate_phis(regs: *mut f64, finals: &[u8; SMALL_BLOCK]) {
    let mut next = [0.0f64; SMALL_BLOCK];
    for i in 0..SMALL_BLOCK {
        // SAFETY: `finals[i] < SMALL_REGISTERS`.
        next[i] = unsafe { *regs.add(usize::from(finals[i])) };
    }
    for (i, &v) in next.iter().enumerate() {
        // SAFETY: `i < SMALL_BLOCK <= SMALL_REGISTERS`.
        unsafe { *regs.add(i) = v };
    }
}

impl Machine {
    pub(super) fn run_reg(&self, phis: &mut [f64], scalars: &[f64], len: usize) -> usize {
        debug_assert!(phis.len() <= SMALL_BLOCK);
        let mut file = [0.0f64; SMALL_REGISTERS];
        let regs = file.as_mut_ptr();
        // SAFETY: `phis.len() <= SMALL_BLOCK` and `scalars` indices validated by `try_reg_only`.
        unsafe { copy_phis_in(regs, phis) };
        for &(register, slot) in &self.scalars {
            // SAFETY: `register < SMALL_REGISTERS` and `slot < scalars.len()`.
            unsafe { *regs.add(usize::from(register)) = *scalars.get_unchecked(usize::from(slot)) };
        }
        let ran = match self.reg_bailouts.as_slice() {
            [b] => self.run_reg_one(regs, *b, len),
            _ => self.run_reg_many(regs, len),
        };
        // SAFETY: `phis.len() <= SMALL_BLOCK`.
        unsafe { copy_phis_out(phis, regs) };
        ran
    }

    fn run_reg_one(&self, regs: *mut f64, b: RegBailout, len: usize) -> usize {
        for k in 0..len {
            // SAFETY: all register indices in `self.reg_steps`, `b`, and `reg_finals` are `< SMALL_REGISTERS`.
            unsafe {
                let acc = exec_steps(regs, &self.reg_steps);
                let lhs = if b.a_acc { acc } else { *regs.add(usize::from(b.a)) };
                let rhs = if b.b_acc { acc } else { *regs.add(usize::from(b.b)) };
                if super::super::run::compare_bool(b.relation, lhs, rhs) {
                    return k;
                }
                rotate_phis(regs, &self.reg_finals);
            }
        }
        len
    }

    fn run_reg_many(&self, regs: *mut f64, len: usize) -> usize {
        for k in 0..len {
            // SAFETY: all indices validated `< SMALL_REGISTERS` by `try_reg_only`.
            unsafe {
                let mut acc = 0.0;
                for &s in &self.reg_steps {
                    acc = exec_one(regs, acc, s);
                }
                if self.reg_bailouts.iter().any(|b| {
                    super::super::run::compare_bool(
                        b.relation,
                        *regs.add(usize::from(b.a)),
                        *regs.add(usize::from(b.b)),
                    )
                }) {
                    return k;
                }
                rotate_phis(regs, &self.reg_finals);
            }
        }
        len
    }
}
