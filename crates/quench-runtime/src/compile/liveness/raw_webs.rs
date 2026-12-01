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
use crate::bytecode::{Function, Op, Successors, Traits, WideInstruction};
use crate::compile::liveness::MethodSite;
use crate::staged::wasm_operation::{Operand, WasmOperation};

/// The raw webs of a function.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct RawWebs {
    /// Per pc, whether the instruction runs its raw form.
    pub(crate) raw_ops: Vec<bool>,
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
        uses: Vec<u16>,
        definitions: Vec<u16>,
        neutral_uses: Vec<u16>,
    },
    /// A copy of `sources` into `destination`.
    Copy { destination: u16, sources: Vec<u16> },
    /// Definitions whose word reads the same raw and boxed.
    Neutral,
}

/// Union-find over value nodes.
/// The web classes: the shared union-find (`crate::webs::DefSets`), and per root whether the
/// class is touched boxed.
struct Classes {
    sets: crate::webs::DefSets,
    boxed: Vec<bool>,
}

impl Classes {
    fn add(&mut self) -> u32 {
        self.boxed.push(false);
        self.sets.add() as u32
    }

    fn len(&self) -> usize {
        self.sets.len()
    }

    fn union(&mut self, left: u32, right: u32) {
        if let Some((kept, absorbed)) = self.sets.union(right as usize, left as usize) {
            self.boxed[kept] |= self.boxed[absorbed];
        }
    }

    fn mark_boxed(&mut self, node: u32) {
        let root = self.sets.root(node as usize);
        self.boxed[root] = true;
    }

    fn is_boxed(&mut self, node: u32) -> bool {
        let root = self.sets.root(node as usize);
        self.boxed[root]
    }
}

/// Live-in nodes beyond this many stay unanalyzed: such a function keeps every web boxed.
const NODE_BUDGET: usize = 1 << 22;

/// The raw webs of the Wasm function `function`, whose registers live on entry to each pc are
/// `live` (one entry per pc, from the liveness pass) and whose instructions touch `transfers`
/// (uses, definitions). A function with exception handlers, or past the node budget, has none.
pub(crate) fn raw_webs(
    function: &Function,
    live: &[RegisterSet],
    transfers: &[(RegisterSet, RegisterSet)],
    constant_neutral: &dyn Fn(usize) -> bool,
    returns_wide: bool,
) -> RawWebs {
    webs(
        function,
        live,
        transfers,
        constant_neutral,
        returns_wide,
        false,
    )
}

/// The registers live before each pc of the lowered Wasm function `function` that hold raw
/// words there, which a collection must not read as `Value`s; `None` where it has no raw op.
pub(crate) fn raw_live(function: &Function) -> Option<Vec<RegisterSet>> {
    if !function
        .instructions()
        .any(|instruction| is_raw(instruction.op()))
    {
        return None;
    }
    let no_method_sites: &[MethodSite] = &[];
    let transfers = super::transfers(function, no_method_sites, &[], &[])?;
    let live = super::solve::analyze_wide(function, &transfers, &Successors::of_code(function));
    Some(webs(function, &live, &transfers, &|_| true, false, true).raw_live)
}

fn webs(
    function: &Function,
    live: &[RegisterSet],
    transfers: &[(RegisterSet, RegisterSet)],
    constant_neutral: &dyn Fn(usize) -> bool,
    returns_wide: bool,
    rewritten: bool,
) -> RawWebs {
    let instructions: Vec<WideInstruction> = function.instructions().collect();
    let count = instructions.len();
    let registers = usize::from(function.registers);
    if !function.handlers.is_empty() || live.len() < count || transfers.len() < count {
        return RawWebs::default();
    }
    let mut classes = Classes {
        sets: crate::webs::DefSets::default(),
        boxed: Vec::new(),
    };
    let Some(live_in) = live_in_nodes(&live[..count], registers, &mut classes) else {
        return RawWebs::default();
    };
    box_entry_values(&mut classes, &live_in);
    let wide_group = wide_groups(
        function,
        &instructions,
        transfers,
        live,
        &live_in,
        &mut classes,
        constant_neutral,
        returns_wide,
        rewritten,
        registers,
    );
    raw_results(&wide_group, &live_in, live, &mut classes, registers)
}

/// The entry writes Values: every live-in node at the entry is boxed.
fn box_entry_values(classes: &mut Classes, live_in: &[Vec<Option<u32>>]) {
    if let Some(entry) = live_in.first() {
        for node in entry.iter().flatten() {
            classes.mark_boxed(*node);
        }
    }
}

/// The wide group of each instruction that has one, by pc, after every instruction's share of the
/// webs.
fn wide_groups(
    function: &Function,
    instructions: &[WideInstruction],
    transfers: &[(RegisterSet, RegisterSet)],
    live: &[RegisterSet],
    live_in: &[Vec<Option<u32>>],
    classes: &mut Classes,
    constant_neutral: &dyn Fn(usize) -> bool,
    returns_wide: bool,
    rewritten: bool,
    registers: usize,
) -> Vec<Option<u32>> {
    let successors = Successors::of_code(function);
    let mut wide_group: Vec<Option<u32>> = vec![None; instructions.len()];
    // Each definition's node by register, for the instruction at hand: cleared after it, so a pc costs its members alone.
    let mut defined: Vec<Option<u32>> = vec![None; registers];
    for (pc, instruction) in instructions.iter().enumerate() {
        let group = web_step(
            classes,
            &mut defined,
            live_in,
            live,
            &successors,
            pc,
            *instruction,
            transfers[pc],
            constant_neutral,
            returns_wide,
            rewritten,
            registers,
        );
        if let Some(group) = group {
            wide_group[pc] = Some(group);
        }
    }
    wide_group
}

/// One instruction's share of the webs: its definitions flow on, its roles join their nodes, and
/// what they leave uncovered is boxed. Returns its wide group, if it has one.
fn web_step(
    classes: &mut Classes,
    defined: &mut [Option<u32>],
    live_in: &[Vec<Option<u32>>],
    live: &[RegisterSet],
    successors: &Successors,
    pc: usize,
    instruction: WideInstruction,
    (uses, definitions): (RegisterSet, RegisterSet),
    constant_neutral: &dyn Fn(usize) -> bool,
    returns_wide: bool,
    rewritten: bool,
    registers: usize,
) -> Option<u32> {
    let roles = roles(instruction, constant_neutral, returns_wide, rewritten);
    flow_nodes(
        classes,
        defined,
        live_in,
        live,
        successors,
        pc,
        definitions,
        registers,
    );
    let (covered_uses, covered_definitions, group) =
        role_coverage(classes, defined, &live_in[pc], &roles, definitions);
    // Every other register the instruction touches, it touches boxed.
    mark_uncovered(
        classes,
        defined,
        &live_in[pc],
        (uses, definitions),
        (covered_uses, covered_definitions),
        registers,
    );
    clear_definitions(defined, definitions, registers);
    group
}

/// Clears the nodes of the registers an instruction defines, after it.
fn clear_definitions(defined: &mut [Option<u32>], definitions: RegisterSet, registers: usize) {
    for register in definitions
        .members()
        .take_while(|&register| register < registers)
    {
        defined[register] = None;
    }
}

/// One instruction's share of the webs: its definitions flow on, its roles join their nodes, and
/// what they leave uncovered is boxed. Returns its wide group, if it has one.
/// The live-in node of each register at each of the first `live.len()` pcs, a fresh node per
/// register live there; None once the classes outgrow `NODE_BUDGET`.
fn live_in_nodes(
    live: &[RegisterSet],
    registers: usize,
    classes: &mut Classes,
) -> Option<Vec<Vec<Option<u32>>>> {
    // The node of each live-in register at each pc.
    let mut live_in: Vec<Vec<Option<u32>>> = Vec::with_capacity(live.len());
    for set in live {
        let mut row = vec![None; registers];
        for register in set.members().take_while(|&register| register < registers) {
            row[register] = Some(classes.add());
        }
        live_in.push(row);
        if classes.len() > NODE_BUDGET {
            return None;
        }
    }
    Some(live_in)
}

/// The flows of one instruction's definitions and live-across registers: each definition's node
/// joins the nodes of its live successors, and each live register the instruction does not define
/// carries its node on to them.
fn flow_nodes(
    classes: &mut Classes,
    defined: &mut [Option<u32>],
    live_in: &[Vec<Option<u32>>],
    live: &[RegisterSet],
    successors: &Successors,
    pc: usize,
    definitions: RegisterSet,
    registers: usize,
) {
    // Each definition is a node, flowing into the successors where its register is live.
    for register in definitions
        .members()
        .take_while(|&register| register < registers)
    {
        let node = classes.add();
        defined[register] = Some(node);
        for (successor, _) in successors.at(pc) {
            if let Some(Some(next)) = live_in.get(successor).map(|row| row[register]) {
                classes.union(node, next);
            }
        }
    }
    carry_live_registers(classes, defined, live_in, live, successors, pc, registers);
}

/// The wide group of an instruction's operands: every wide use and definition joins one node, and
/// the neutral uses are covered without one. Returns the covered uses and definitions, and the group.
fn wide_coverage(
    classes: &mut Classes,
    defined: &[Option<u32>],
    row: &[Option<u32>],
    wide_uses: &[u16],
    wide_definitions: &[u16],
    neutral_uses: &[u16],
) -> (RegisterSet, RegisterSet, u32) {
    let mut covered_uses = RegisterSet::default();
    let mut covered_definitions = RegisterSet::default();
    for &register in neutral_uses {
        covered_uses.insert(usize::from(register));
    }
    let wide = classes.add();
    for &register in wide_uses {
        let node = row
            .get(usize::from(register))
            .copied()
            .flatten()
            .unwrap_or_else(|| classes.add());
        classes.union(node, wide);
        covered_uses.insert(usize::from(register));
    }
    for &register in wide_definitions {
        if let Some(node) = defined.get(usize::from(register)).copied().flatten() {
            classes.union(node, wide);
        }
        covered_definitions.insert(usize::from(register));
    }
    (covered_uses, covered_definitions, wide)
}

/// The nodes of one instruction's roles: the wide group of its operands, and the nodes of its
/// copied or neutral registers. Returns the registers whose uses and definitions it covers, and
/// its wide group if it has one.
fn role_coverage(
    classes: &mut Classes,
    defined: &[Option<u32>],
    row: &[Option<u32>],
    roles: &Option<Roles>,
    definitions: RegisterSet,
) -> (RegisterSet, RegisterSet, Option<u32>) {
    let use_node = |classes: &mut Classes, register: u16| -> u32 {
        // A use of a register not live on entry reads a value no definition reached: a fresh node.
        row.get(usize::from(register))
            .copied()
            .flatten()
            .unwrap_or_else(|| classes.add())
    };
    let mut covered_uses = RegisterSet::default();
    let mut covered_definitions = RegisterSet::default();
    let mut group = None;
    match roles {
        Some(Roles::Wide {
            uses: wide_uses,
            definitions: wide_definitions,
            neutral_uses,
        }) => {
            let (wide_covered_uses, wide_covered_definitions, wide) = wide_coverage(
                classes,
                defined,
                row,
                wide_uses,
                wide_definitions,
                neutral_uses,
            );
            covered_uses = wide_covered_uses;
            covered_definitions = wide_covered_definitions;
            group = Some(wide);
        }
        Some(Roles::Copy {
            destination,
            sources,
        }) => {
            if let Some(node) = defined.get(usize::from(*destination)).copied().flatten() {
                for &source in sources {
                    let from = use_node(classes, source);
                    classes.union(node, from);
                    covered_uses.insert(usize::from(source));
                }
                covered_definitions.insert(usize::from(*destination));
            }
        }
        Some(Roles::Neutral) => covered_definitions = definitions,
        None => {}
    }
    (covered_uses, covered_definitions, group)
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
        if uses.contains(register) && !covered_uses.contains(register) {
            let node = row
                .get(register)
                .copied()
                .flatten()
                .unwrap_or_else(|| classes.add());
            classes.mark_boxed(node);
        }
        if definitions.contains(register) && !covered_definitions.contains(register) {
            if let Some(node) = defined[register] {
                classes.mark_boxed(node);
            }
        }
    }
}

/// The raw ops and raw live registers of the webs the classes leave unboxed.
fn raw_results(
    wide_group: &[Option<u32>],
    live_in: &[Vec<Option<u32>>],
    live: &[RegisterSet],
    classes: &mut Classes,
    registers: usize,
) -> RawWebs {
    let raw_ops = wide_group
        .iter()
        .map(|group| group.is_some_and(|group| !classes.is_boxed(group)))
        .collect();
    let raw_live = live_in
        .iter()
        .zip(live)
        .map(|(row, set)| {
            let mut raw = RegisterSet::default();
            for register in set.members().take_while(|&register| register < registers) {
                if row[register].is_some_and(|node| !classes.is_boxed(node)) {
                    raw.insert(register);
                }
            }
            raw
        })
        .collect();
    RawWebs { raw_ops, raw_live }
}

/// Switches each op of the Wasm function `function` whose wide web is raw to its raw form
/// (`raw_form`). `constant_neutral` and `returns_wide` are as `raw_webs`'. A function past the
/// liveness budget or the root-map width keeps every op boxed. Returns the live sets it solved,
/// which are the live sets of the function as it stands after the switch: a raw form has its
/// boxed op's transfers and control flow, so only the opcodes change. `None` where it solved none.
pub(crate) fn use_raw_forms(
    function: &mut Function,
    constant_neutral: &dyn Fn(usize) -> bool,
    returns_wide: bool,
) -> Option<Vec<RegisterSet>> {
    let no_method_sites: &[MethodSite] = &[];
    let transfers = super::transfers(function, no_method_sites, &[], &[])?;
    let live = super::solve::analyze_wide(function, &transfers, &Successors::of_code(function));
    let webs = raw_webs(function, &live, &transfers, constant_neutral, returns_wide);
    for (pc, raw) in webs.raw_ops.iter().enumerate() {
        if !raw {
            continue;
        }
        let packed = function.code[pc];
        let op = function.instruction_at(pc).op();
        let Some(raw_op) = raw_form(op) else { continue };
        if packed.is_wide() {
            crate::bytecode::wide_entry_mut(&mut function.wide, packed).set_op(raw_op);
        } else {
            function.code[pc].set_op(raw_op);
        }
    }
    Some(live)
}

mod flow;
mod roles;
use flow::carry_live_registers;
use roles::roles;

#[cfg(test)]
#[path = "raw_webs_tests.rs"]
mod tests;
