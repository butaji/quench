//! Which Wasm values may live in their registers as raw machine words (an i64 or f64's bits)
//! rather than as `Value`s: the interpreter then runs an i64 or f64 op as its C analogue plus
//! dispatch and decode, with no tag checks and no boxes (`raw-registers-design.md`).
//!
//! The unit is the *web*: a register's definitions and uses connected through the values that
//! flow between them, as register allocators build them. The lowering allocates operand-stack
//! registers by depth, so one register is an i64 temporary in one place and a reference in
//! another; its webs are separate. Every instruction touches each register it reads or writes
//! (`uses`, `definitions`: generated from the opcode table, never listed here) in one of three
//! roles:
//! - *wide*: an i64 operand or result of an op that has a raw form (`raw_form`). All wide
//!   operands of one instruction share a web class, so its raw form reads and writes raw words only;
//! - *copy*: a move or select, which carries bits without reading them: its result joins its sources;
//! - *neutral*: a constant load or fill whose `Value` is the constant's own word, which a raw and
//!   a boxed register hold alike: it joins whatever web its register's uses decide;
//! - *boxed*: everything else, including the entry's parameters and the initial registers.
//!
//! A raw word a tag claims would read as a reference; the collector reads registers through
//! liveness masks and marks a handle only where it names an occupied record (bounds- and
//! occupancy-checked, as for a stale word above a window's fill), so such a word at worst keeps
//! a record alive until its register is overwritten.
//!
//! A web touched in the boxed role holds `Value`s; every other web holds raw words. The
//! collector scans a register at a pc only where it is live and its web there is boxed
//! (`RawWebs::raw_live`), and an instruction switches to its raw form where its wide web is raw
//! (`RawWebs::raw_ops`).

use super::RegisterSet;
use crate::WasmType;
use crate::bitset::BitSet;
use crate::bytecode::{Algebra, fold};
use crate::bytecode::{Function, Op, Register, Successors, Traits, WideInstruction};
use crate::compile::liveness::MethodSite;
use crate::staged::wasm_operation::{Operand, WasmOperation};

/// The raw webs of a function.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct RawWebs {
    /// Per pc, whether the instruction runs its raw form.
    pub(crate) raw_ops: BitSet,
    /// Per pc, the registers live on entry whose value there is a raw word.
    pub(crate) raw_live: Vec<RegisterSet>,
}

const fn wide(ty: WasmType) -> bool {
    matches!(ty, WasmType::I64 | WasmType::F64)
}

/// The families a boxed op and its raw form share (their catalog rows' family traits).
const RAW_FAMILIES: u128 = Traits::I64_BINARY_FAMILY
    .union(Traits::I64_BINARY_IMMEDIATE_FAMILY)
    .union(Traits::I64_UNARY_FAMILY)
    .union(Traits::F64_BINARY_FAMILY)
    .union(Traits::F64_UNARY_FAMILY)
    .union(Traits::RETURN_FAMILY)
    .union(Traits::STRUCT_GET_FAMILY)
    .union(Traits::STRUCT_SET_FAMILY)
    .union(Traits::ARRAY_GET_FAMILY)
    .union(Traits::ARRAY_SET_FAMILY)
    .0;

/// The raw form of `op`: the opcode that runs the same operation over raw i64 registers, the
/// raw row of `op`'s family. A raw op has none.
pub(crate) fn raw_form(op: Op) -> Option<Op> {
    RAW_FORMS[op as usize]
}

/// `raw_form_scan` of every op, tabled once at compile time.
const RAW_FORMS: [Option<Op>; Op::COUNT] = {
    let mut table = [None; Op::COUNT];
    let mut index = 0;
    while index < Op::COUNT {
        if let Some(op) = Op::from_index(index) {
            table[index] = raw_form_scan(op);
        }
        index += 1;
    }
    table
};

/// The raw row of `op`'s family, found by scanning the catalog.
const fn raw_form_scan(op: Op) -> Option<Op> {
    if is_raw(op) {
        return None;
    }
    let family = op.traits().0 & RAW_FAMILIES;
    if family == 0 {
        return None;
    }
    let mut index = 0;
    while index < Op::COUNT {
        if let Some(candidate) = Op::from_index(index)
            && is_raw(candidate)
            && candidate.traits().0 & RAW_FAMILIES == family
        {
            return Some(candidate);
        }
        index += 1;
    }
    None
}

/// Whether `operation` is an f64 operator whose result depends on a NaN operand only through
/// its being a NaN (Wasm leaves such a result's payload open): its raw and boxed forms read any
/// word of an f64 register.
fn nan_agnostic(operation: WasmOperation) -> bool {
    use crate::staged::wasm_float::Float;
    match operation {
        WasmOperation::FloatBinary {
            operator,
            float: Float::F64,
        } => operator.nan_agnostic(),
        WasmOperation::FloatUnary {
            operator,
            float: Float::F64,
        } => operator.nan_agnostic(),
        _ => false,
    }
}

/// Whether `op` is a raw form: analyzing code the lowering already switched finds its webs again.
const fn is_raw(op: Op) -> bool {
    op.traits().has(Traits::RAW_FORM)
}

/// How an instruction touches its registers, where it is not all boxed.
enum Roles {
    /// A raw-capable op: these registers are its wide operands (uses) and result (definitions).
    Wide {
        uses: Vec<Register>,
        definitions: Vec<Register>,
        neutral_uses: Vec<Register>,
    },
    /// A copy of `sources` into `destination`.
    Copy {
        destination: Register,
        sources: Vec<Register>,
    },
    /// Definitions whose word reads the same raw and boxed.
    Neutral,
}

/// Union-find over value nodes.
/// The web classes: the shared union-find (`crate::webs::DefSets`), and per root whether the
/// class is touched boxed.
struct Classes {
    sets: crate::webs::DefSets,
    boxed: BitSet,
}

impl Classes {
    fn add(&mut self) -> u32 {
        let node = self.sets.add();
        self.boxed.grow(node + 1);
        node as u32
    }

    fn len(&self) -> usize {
        self.sets.len()
    }

    fn union(&mut self, left: u32, right: u32) {
        if let Some((kept, absorbed)) = self.sets.union(right as usize, left as usize)
            && self.boxed.contains(absorbed)
        {
            self.boxed.insert(kept);
        }
    }

    fn mark_boxed(&mut self, node: u32) {
        let root = self.sets.root(node as usize);
        self.boxed.insert(root);
    }

    fn is_boxed(&mut self, node: u32) -> bool {
        let root = self.sets.root(node as usize);
        self.boxed.contains(root)
    }
}

/// Live-in nodes beyond this many stay unanalyzed: such a function keeps every web boxed.
const NODE_BUDGET: usize = 1 << 22;

/// The raw webs of the Wasm function `function`, whose registers live on entry to each pc are
/// `live` (one entry per pc, from the liveness pass) and whose instructions touch `transfers`
/// (uses, definitions). A function with exception handlers, or past the node budget, has none.
#[cfg(test)]
pub(crate) fn raw_webs(
    function: &Function,
    successors: &Successors,
    live: &[RegisterSet],
    transfers: &[(RegisterSet, RegisterSet)],
    constant_neutral: &dyn Fn(usize) -> bool,
    returns_wide: bool,
) -> RawWebs {
    webs(&WebsQuery {
        function,
        successors,
        live,
        transfers,
        constant_neutral,
        returns_wide,
        rewritten: false,
        compute_raw_live: true,
    })
}

fn webs(q: &WebsQuery<'_>) -> RawWebs {
    let count = q.function.code.len();
    let registers = usize::from(q.function.registers);
    if !q.function.handlers.is_empty() || q.live.len() < count || q.transfers.len() < count {
        return RawWebs::default();
    }
    let mut classes = Classes {
        sets: crate::webs::DefSets::default(),
        boxed: BitSet::default(),
    };
    let leaders = q.successors.leaders(count);
    let Some(entries) = BlockEntries::build(&q.live[..count], &leaders, registers, &mut classes)
    else {
        return RawWebs::default();
    };
    box_entry_values(&mut classes, &entries);
    let state = WalkState::new(q, &mut classes, &entries, &leaders, registers);
    let (mut state, wide_group, overflow) = fold(
        q.function,
        WideGroups {
            state,
            wide_group: vec![None; count],
            budget_exceeded: false,
        },
    );
    finish_webs(&mut state, &wide_group, overflow, count, registers)
}

fn finish_webs(
    state: &mut WalkState<'_>,
    wide_group: &[Option<u32>],
    overflow: bool,
    count: usize,
    registers: usize,
) -> RawWebs {
    if overflow {
        return RawWebs::default();
    }
    let raw_ops = BitSet::from_fn(wide_group.len(), |pc| {
        wide_group[pc].is_some_and(|group| !state.classes.is_boxed(group))
    });
    let raw_live = match state.changes.as_deref() {
        Some(changes) => reconstruct_raw_live(
            count,
            registers,
            state.classes,
            state.entries,
            state.leaders,
            state.live,
            changes,
        ),
        None => Vec::new(),
    };
    RawWebs { raw_ops, raw_live }
}

/// The wide group of each instruction that has one, by pc, after walking instructions in order.
struct WideGroups<'a> {
    state: WalkState<'a>,
    wide_group: Vec<Option<u32>>,
    budget_exceeded: bool,
}

impl<'a> Algebra for WideGroups<'a> {
    type Out = (WalkState<'a>, Vec<Option<u32>>, bool);

    fn instr(&mut self, pc: usize, instruction: WideInstruction) {
        if self.budget_exceeded {
            return;
        }
        let group = web_step(&mut self.state, pc, instruction);
        if let Some(group) = group {
            self.wide_group[pc] = Some(group);
        }
        if self.state.classes.len() > NODE_BUDGET {
            self.budget_exceeded = true;
        }
    }

    fn finish(self) -> Self::Out {
        (self.state, self.wide_group, self.budget_exceeded)
    }
}

/// One instruction's share of the webs, returning its wide group if it has one.
fn web_step(state: &mut WalkState<'_>, pc: usize, instruction: WideInstruction) -> Option<u32> {
    if state.leaders.contains(pc) {
        apply_block_entry(
            state.entries,
            pc,
            &mut state.current,
            &mut state.active,
        );
    }
    let (uses, definitions) = state.transfers[pc];
    for register in definitions
        .members()
        .take_while(|&register| register < state.registers)
    {
        state.defined[register] = Some(state.classes.add());
    }
    let roles = roles(
        instruction,
        state.constant_neutral,
        state.returns_wide,
        state.rewritten,
    );
    let (covered_uses, covered_definitions, group) = role_coverage(
        state.classes,
        &state.defined,
        &state.current,
        &roles,
        definitions,
    );
    mark_uncovered(
        state.classes,
        &state.defined,
        &state.current,
        (uses, definitions),
        (covered_uses, covered_definitions),
        state.registers,
    );
    finish_step(state, pc, definitions);
    group
}

fn finish_step(state: &mut WalkState<'_>, pc: usize, definitions: RegisterSet) {
    let next_pc = pc + 1;
    if next_pc < state.live.len() && !state.leaders.contains(next_pc) {
        advance_fallthrough(state, next_pc, definitions);
    } else {
        union_terminator(state, pc);
    }
    for register in definitions
        .members()
        .take_while(|&register| register < state.registers)
    {
        state.defined[register] = None;
    }
}

/// Marks boxed the node of each use or definition of an instruction that its roles do not cover.
fn mark_uncovered(
    classes: &mut Classes,
    defined: &[Option<u32>],
    row: &[Option<u32>],
    (uses, definitions): (RegisterSet, RegisterSet),
    (covered_uses, covered_definitions): (RegisterSet, RegisterSet),
    registers: usize,
) {
    for register in (uses | definitions)
        .members()
        .take_while(|&register| register < registers)
    {
        if uses.contains(register)
            && !covered_uses.contains(register)
            && let Some(node) = row.get(register).copied().flatten()
        {
            classes.mark_boxed(node);
        }
        if definitions.contains(register)
            && !covered_definitions.contains(register)
            && let Some(node) = defined[register]
        {
            classes.mark_boxed(node);
        }
    }
}

mod coverage;
mod entries;
mod flow;
mod roles;
use coverage::role_coverage;
pub(crate) use entries::{raw_live, use_raw_forms};
use flow::{
    BlockEntries, WalkState, WebsQuery, advance_fallthrough, apply_block_entry, box_entry_values,
    reconstruct_raw_live, union_terminator,
};
use roles::roles;

#[cfg(test)]
#[path = "raw_webs_tests.rs"]
mod tests;
