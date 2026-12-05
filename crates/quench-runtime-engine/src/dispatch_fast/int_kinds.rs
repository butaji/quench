//! Int32 register kinds of a function's view (D1/D2 of the cheap-ops design): which registers
//! hold an int32 at every read, so an operator record reading only such registers runs a form
//! with no tag tests (`operator_row`'s `OPERANDS_PROVEN*`).
//!
//! A register's kind is the join of the kinds of every instruction that defines it, solved
//! optimistically to a fixpoint over the function (a loop counter's `i = 0; i++` cycle starts
//! int32 and stays so):
//! - `Int32`: always an int32. An int32 `LoadConst`; a `Move` of an `Int32` register; a bitwise
//!   `| & ^ << >>` (or `>>>` by a constant count of 1 to 31) with at least one Number operand
//!   (the other operand is then a Number too, or the operator throws: a BigInt mixed with a
//!   Number is a TypeError), whose result is an int32.
//! - `Speculative`: an int32 until an `IncDec` of it overflows (`i++` past 2^31 - 1), and a Number
//!   always. The interpreter checks it where it is defined, never where it is read: the overflowing
//!   update runs the VM's increment (`Vm::inc_dec_value` or the general loop's `IncDec` arm), which
//!   retires every speculating record of the VM to its checked form before the double is written
//!   (`Vm::retire_int_speculation`), as the lane does after native code (`admission::retire_after_native`).
//! - `Tagged`: anything else, including every register live at the function's entry
//!   (parameters, `this`, values a caller or a resumption put there).
//!
//! The kinds hold only where every write of a register goes through its function's instructions,
//! which the view's own constraints give: no dynamic scope access (a direct `eval` or `with`),
//! no superinstructions (whose nested writes the pass does not decode), and a liveness mask that
//! names the entry-live registers precisely (not windowed).
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::{ImmediateRole, OperandKind, WideInstruction};
use quench_runtime::compile::liveness::RegisterMasks;
use quench_runtime::staged::meaning::{Meaning, means};
use quench_runtime::value::Value;

pub(crate) use quench_runtime::vm::engine_types::Kind;

/// The kinds of a function's registers below the width the analysis covered: one per register,
/// the join over every definition, and, where the function's control flow is solved, one per
/// register at each pc, the join over the definitions that reach it. A register a function
/// reuses for an int32 and for another value (P1 int_loop's `c + 1` and `a >>> 3` temporaries)
/// is then proven where only its int32 definitions reach (P1 int_loop no-JIT, x86_64,
/// 2026-11-29: 191 -> 164 Ir per iteration, its xors and shifts on proven forms).
pub(crate) struct IntKinds {
    kinds: Vec<Kind>,
    /// The registers `at` follows (`mixed`): every other register's kind is its one in `kinds`.
    followed: Vec<u16>,
    /// Each pc's kinds of `followed` before it runs, `followed.len()` per pc (`flow`).
    at: Vec<Kind>,
    /// The registers of a `Speculative` kind at some pc.
    speculative: Vec<u16>,
}

impl IntKinds {
    /// `register`'s kind before the instruction at `pc`; `Tagged` past the covered registers.
    pub(crate) fn of(&self, pc: usize, register: u16) -> Kind {
        match self
            .followed
            .iter()
            .position(|&followed| followed == register)
        {
            Some(slot) => self
                .at
                .get(pc * self.followed.len() + slot)
                .copied()
                .unwrap_or(Kind::Tagged),
            None => self
                .kinds
                .get(usize::from(register))
                .copied()
                .unwrap_or(Kind::Tagged),
        }
    }

    /// The registers of a `Speculative` kind at some pc: an int32 until an update of one overflows.
    pub(crate) fn speculative(&self) -> impl Iterator<Item = u16> + '_ {
        self.speculative.iter().copied()
    }

    /// Whether `register` holds an int32 before the instruction at `pc` while speculation stands.
    pub(crate) fn proven(&self, pc: usize, register: u16) -> bool {
        self.of(pc, register) != Kind::Tagged
    }
}

/// Whether the speculative kinds stood on this thread: once an update overflowed one, no later
/// view speculates (its loops would overflow again and retire again).
#[thread_local]
static SPECULATION_RETIRED: std::cell::Cell<bool> = std::cell::Cell::new(false);

/// Whether a view may speculate: none overflowed on this thread yet.
pub(crate) fn speculation_allowed() -> bool {
    !SPECULATION_RETIRED.get()
}

/// Notes that a speculative kind overflowed; returns whether it was the first time.
pub(crate) fn note_retired() -> bool {
    !SPECULATION_RETIRED.replace(true)
}

/// The registers `masks` covers per pc, `None` for a windowed mask.
pub(crate) fn covered(masks: &RegisterMasks) -> Option<usize> {
    match masks {
        RegisterMasks::Narrow(_) => Some(u64::BITS as usize),
        RegisterMasks::Half(_) => Some(u128::BITS as usize),
        RegisterMasks::Wide(_) => {
            Some(quench_runtime::compile::liveness::RegisterSet::BITS as usize)
        }
        RegisterMasks::Windowed { .. } => None,
    }
}

/// The kinds of the registers of the function decoded as `decoded`, over its program's
/// `constants`, with its liveness `masks`; `None` where the function admits no kinds (see the
/// module documentation). `speculate` admits `Speculative` kinds; `handlers` (the function has
/// exception handlers, whose edges the flow does not follow) keeps one kind per register.
pub(crate) fn analyze(
    decoded: &[WideInstruction],
    constants: &[Value],
    masks: Option<&RegisterMasks>,
    registers: usize,
    dynamic_scope: bool,
    speculate: bool,
    handlers: bool,
) -> Option<IntKinds> {
    if dynamic_scope || decoded.is_empty() {
        return None;
    }
    let masks = masks?;
    let width = covered(masks)?.min(registers);
    let entry = masks.get(0)?;
    if decoded.iter().any(|instruction| {
        instruction.op().immediate_role() == ImmediateRole::SuperinstructionIndex
    }) {
        return None;
    }
    let entry_kinds: Vec<Kind> = (0..width)
        .map(|register| {
            if entry.contains(register) {
                Kind::Tagged
            } else {
                Kind::Int32
            }
        })
        .collect();
    let mut kinds = entry_kinds.clone();
    let defs: Vec<Defined> = decoded
        .iter()
        .map(|&instruction| defined(instruction))
        .collect();
    solve(decoded, &defs, constants, &mut kinds, speculate);
    let (followed, at) = followed_flow(
        decoded,
        &defs,
        constants,
        &kinds,
        &entry_kinds,
        handlers,
        speculate,
    );
    let speculative = if speculate {
        speculative(&kinds, &followed, &at)
    } else {
        Vec::new()
    };
    let proven = kinds.iter().chain(&at).any(|kind| *kind != Kind::Tagged);
    proven.then_some(IntKinds {
        kinds,
        followed,
        at,
        speculative,
    })
}

/// The registers the flow follows and each pc's kinds of them. The flow pays only where a
/// register one kind per register leaves `Tagged` has a definition of an int32 that a proven form
/// would read (`mixed`); with `handlers` (whose edges the flow does not follow) it follows none.
fn followed_flow(
    decoded: &[WideInstruction],
    defs: &[Defined],
    constants: &[Value],
    kinds: &[Kind],
    entry_kinds: &[Kind],
    handlers: bool,
    speculate: bool,
) -> (Vec<u16>, Vec<Kind>) {
    let followed = if handlers {
        Vec::new()
    } else {
        mixed(decoded, defs, constants, kinds, speculate)
    };
    let at = flow(
        decoded,
        defs,
        constants,
        kinds,
        entry_kinds,
        &followed,
        speculate,
    )
    .unwrap_or_default();
    let followed = if at.is_empty() { Vec::new() } else { followed };
    (followed, at)
}

/// One kind per register in `kinds`, raised to the fixpoint of every definition's kind
/// (`defs`, one per instruction of `decoded`).
fn solve(
    decoded: &[WideInstruction],
    defs: &[Defined],
    constants: &[Value],
    kinds: &mut [Kind],
    speculate: bool,
) {
    let width = kinds.len();
    loop {
        let mut changed = false;
        for (&instruction, &(defined, single)) in decoded.iter().zip(defs) {
            if let Some(own) = single.map(usize::from) {
                if own < width && kinds[own] != Kind::Tagged {
                    let kind = kind_of(instruction, constants, kinds, speculate);
                    changed |= kind > kinds[own];
                    kinds[own] = kinds[own].max(kind);
                }
                continue;
            }
            for register in defined.members().take_while(|&register| register < width) {
                changed |= kinds[register] != Kind::Tagged;
                kinds[register] = Kind::Tagged;
            }
        }
        if !changed {
            break;
        }
    }
}

/// The registers of a `Speculative` kind in `kinds` or, for a register `followed`, at some pc of `at`.
fn speculative(kinds: &[Kind], followed: &[u16], at: &[Kind]) -> Vec<u16> {
    let mut speculative: Vec<u16> = (0..kinds.len() as u16)
        .filter(|&register| kinds[usize::from(register)] == Kind::Speculative)
        .collect();
    for (slot, &register) in followed.iter().enumerate() {
        if at
            .iter()
            .skip(slot)
            .step_by(followed.len())
            .any(|kind| *kind == Kind::Speculative)
            && !speculative.contains(&register)
        {
            speculative.push(register);
        }
    }
    speculative
}

/// The registers the operands of operator and comparison-jump records read.
// HAND-WRITTEN [Meaning Binary; Meaning CompareJump]
// Why: tests Binary and CompareJump meaning by hand to collect the operand registers each row reads.
// Delete by: a reads query on the staged Binary and CompareJump rows (staged/effects.rs) replaces these meaning checks.
fn operand_registers_read(
    decoded: &[WideInstruction],
) -> quench_runtime::compile::liveness::RegisterSet {
    let mut read = quench_runtime::compile::liveness::RegisterSet::default();
    for &instruction in decoded {
        if quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::Binary,
        ) || quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::CompareJump,
        ) {
            for operand in [instruction.operand_b(), instruction.operand_c()] {
                if let (Some(OperandKind::Register), Some(register)) =
                    (operand.kind(), operand.register_index())
                {
                    read.insert(usize::from(register));
                }
            }
        }
    }
    read
}

/// Whether a register of `Tagged` kind in `kinds` (one per register) has a definition of an
/// int32 kind and an operator or comparison jump reads it: a read the flow may prove where only
/// such definitions reach, which then takes a proven form.
fn mixed(
    decoded: &[WideInstruction],
    defs: &[Defined],
    constants: &[Value],
    kinds: &[Kind],
    speculate: bool,
) -> Vec<u16> {
    let read = operand_registers_read(decoded);
    let mut candidates: Vec<u16> = Vec::new();
    for (&instruction, &(_, single)) in decoded.iter().zip(defs) {
        if let Some(register) = single.filter(|&register| {
            read.contains(usize::from(register))
                && kinds.get(usize::from(register)) == Some(&Kind::Tagged)
        }) && !candidates.contains(&register)
            && kind_of(instruction, constants, kinds, speculate) != Kind::Tagged
        {
            candidates.push(register);
        }
    }
    candidates
}

/// The most kinds `flow` keeps (pcs times registers): past it a function keeps one per register.
const MOST_FLOW_KINDS: usize = 1 << 20;

/// Each pc's kinds of `followed` before it runs, solved forward over the function's normal
/// control flow from `entry`, the kinds at its start: a pc's kind of a register is the join of
/// what each predecessor leaves in it, every other register read at its one kind in `kinds`.
/// `None` for no register followed or past `MOST_FLOW_KINDS`.
fn flow(
    decoded: &[WideInstruction],
    defs: &[Defined],
    constants: &[Value],
    kinds: &[Kind],
    entry: &[Kind],
    followed: &[u16],
    speculate: bool,
) -> Option<Vec<Kind>> {
    let (len, width) = (decoded.len(), followed.len());
    if width == 0 || len.checked_mul(width)? > MOST_FLOW_KINDS {
        return None;
    }
    let mut at = vec![Kind::Int32; len * width];
    for (slot, &register) in followed.iter().enumerate() {
        at[slot] = entry
            .get(usize::from(register))
            .copied()
            .unwrap_or(Kind::Tagged);
    }
    let mut state = FlowState {
        at,
        width,
        reached: vec![false; len],
        queued: vec![false; len],
        work: vec![0],
    };
    (state.reached[0], state.queued[0]) = (true, true);
    let (mut file, mut out) = (kinds.to_vec(), vec![Kind::Int32; width]);
    while let Some(pc) = state.work.pop() {
        state.queued[pc] = false;
        step(
            decoded[pc],
            defs[pc],
            constants,
            followed,
            &state.at[pc * width..(pc + 1) * width],
            &mut file,
            &mut out,
            speculate,
        );
        quench_runtime::bytecode::for_each_instruction_successor(pc, decoded[pc], |next| {
            state.join(next, &out);
        });
    }
    Some(state.at)
}

/// The forward flow's state: each pc's kinds of the followed registers, which pcs are reached,
/// and the pcs whose kinds still have to flow on.
struct FlowState {
    at: Vec<Kind>,
    width: usize,
    reached: Vec<bool>,
    queued: Vec<bool>,
    work: Vec<usize>,
}

impl FlowState {
    /// Joins the kinds `out` leaves into `next`'s, queuing `next` where they change.
    fn join(&mut self, next: usize, out: &[Kind]) {
        let width = self.width;
        let Some(slot) = self.at.get_mut(next * width..(next + 1) * width) else {
            return;
        };
        let mut changed = !self.reached[next];
        if changed {
            slot.copy_from_slice(out);
            self.reached[next] = true;
        }
        for (kind, &left) in slot.iter_mut().zip(out) {
            if left > *kind {
                *kind = left;
                changed = true;
            }
        }
        if changed && !self.queued[next] {
            self.queued[next] = true;
            self.work.push(next);
        }
    }
}

/// `out`, the kinds of `followed` after `instruction` (which writes `defined`), from `before`,
/// theirs before it; `file` holds every other register's one kind. Its single result register
/// takes the kind it defines, and every other register it writes is `Tagged`.
#[allow(clippy::too_many_arguments)]
fn step(
    instruction: WideInstruction,
    (defined, single): Defined,
    constants: &[Value],
    followed: &[u16],
    before: &[Kind],
    file: &mut [Kind],
    out: &mut [Kind],
    speculate: bool,
) {
    out.copy_from_slice(before);
    for (slot, &register) in followed
        .iter()
        .enumerate()
        .filter(|(_, register)| defined.contains(usize::from(**register)))
    {
        out[slot] = if single == Some(register) {
            for (&register, &kind) in followed.iter().zip(before) {
                file[usize::from(register)] = kind;
            }
            kind_of(instruction, constants, file, speculate)
        } else {
            Kind::Tagged
        };
    }
}

/// The registers an instruction writes, and its result register where that is the only one.
type Defined = (quench_runtime::compile::liveness::RegisterSet, Option<u16>);

fn defined(instruction: WideInstruction) -> Defined {
    let defined = quench_runtime::compile::liveness::definitions(instruction, &[]);
    (
        defined,
        instruction.defined_register().filter(|&register| {
            defined == quench_runtime::compile::liveness::register_bit(register)
        }),
    )
}

/// The kind a `Binary` record defines (`kind_of`): an int32 for a bitwise operator whose result is
/// one, when an operand is a Number.
fn binary_kind(
    instruction: WideInstruction,
    constants: &[Value],
    register_kind: impl Fn(u16) -> Kind,
) -> Kind {
    // A bitwise operator whose result is an int32 whatever its operands (not `>>>`).
    // `>>>` by a constant count of 1 to 31 leaves an int32 too (its result is below 2^31).
    let count = match instruction.operand_c().kind() {
        Some(OperandKind::Constant) => constants
            .get(usize::from(instruction.operand_c().payload()))
            .and_then(|constant| constant.as_number()),
        _ => None,
    };
    let int32 = matches!(quench_runtime::staged::BinaryClass::of_operator(instruction.binary_operator()),
            quench_runtime::staged::BinaryClass::Bitwise(operation) if operation.result_is_int32(count));
    if !int32 {
        return Kind::Tagged;
    }
    // A Number operand: a register of an int32 kind (a speculative one is a Number too),
    // or a Number constant.
    let number = |operand: quench_runtime::bytecode::Operand| match operand.kind() {
        Some(OperandKind::Register) => operand
            .register_index()
            .is_some_and(|register| register_kind(register) != Kind::Tagged),
        Some(OperandKind::Constant) => constants
            .get(usize::from(operand.payload()))
            .is_some_and(|constant| constant.as_number().is_some()),
        _ => false,
    };
    if number(instruction.operand_b()) || number(instruction.operand_c()) {
        Kind::Int32
    } else {
        Kind::Tagged
    }
}

/// The kind of the value `instruction` defines in its result register, given the current `kinds`.
// HAND-WRITTEN [Meaning Binary; Meaning IncDec; Meaning LoadConst; Meaning Move]
// Why: dispatches per meaning (LoadConst, Move, IncDec, Binary) by hand to derive the result kind of a row.
// Delete by: a result kind query on the staged row (staged/ rows), with kinds proven at publish, replaces this chain.
fn kind_of(
    instruction: WideInstruction,
    constants: &[Value],
    kinds: &[Kind],
    speculate: bool,
) -> Kind {
    if instruction.result_flags() != 0 {
        return Kind::Tagged;
    }
    let register_kind = |register: u16| {
        kinds
            .get(usize::from(register))
            .copied()
            .unwrap_or(Kind::Tagged)
    };
    let untargeted = instruction.numeric_local_target().is_none();
    if means(instruction, Meaning::LoadConst) {
        match constants.get(instruction.constant_index()) {
            Some(constant) if constant.as_int().is_some() => Kind::Int32,
            _ => Kind::Tagged,
        }
    } else if means(instruction, Meaning::Move) {
        register_kind(instruction.register_b())
    } else if means(instruction, Meaning::IncDec) && speculate && untargeted {
        match register_kind(instruction.register_b()) {
            Kind::Tagged => Kind::Tagged,
            _ => Kind::Speculative,
        }
    } else if means(instruction, Meaning::Binary) && untargeted {
        binary_kind(instruction, constants, register_kind)
    } else {
        Kind::Tagged
    }
}
