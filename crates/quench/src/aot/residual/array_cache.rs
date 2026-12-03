//! The header words of growing arrays in a residual function: a must-available table over its control flow, keyed by the
//! register an element access reads or stores through. An access loads the array's values pointer and length word once,
//! into two variables (`Key::GrownValues`, `Key::GrownLength`); a later access that every path reaches with the key
//! still available reads them, with no load. A write to the register and a call kill the key. A store that may grow
//! the array kills every key but its own: its growth edge reloads the variables of the array it grew (`reload_header`).
use super::avail::must_available;
use super::heap::Facts;
use super::kinds::{self, Val};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{
    ControlFlowLayout, Decoder, Register, Superinstruction, WideInstruction,
};
use quench_runtime::compile::liveness::{self, RegisterSet};

/// The table of one function: the registers its element rows read or store growing arrays through (`registers`, one
/// key each), and the keys available on entry to each pc.
pub(super) struct ArrayCache {
    /// Whether any register is keyed: a table with none kills nothing it must.
    active: bool,
    registers: Vec<Register>,
    /// The instructions that call or may grow an array: each kills every key.
    calls: BitSet,
    /// The keys available on entry to each pc.
    avail: Vec<BitSet>,
}

impl ArrayCache {
    /// The table of a function whose instructions are `code` with kinds `states` (`None` where unreached), over the
    /// program's `superinstructions`. A function that catches or branches by table is not keyed: its successors are
    /// not all known here.
    pub(super) fn of(
        code: &[WideInstruction],
        states: &[Option<Vec<Val>>],
        facts: &Facts,
        superinstructions: &[Superinstruction],
        catches: bool,
    ) -> Self {
        let n = code.len();
        let branches_by_table = code
            .iter()
            .any(|i| i.op().control_flow_layout() == ControlFlowLayout::BranchTable);
        if catches || branches_by_table {
            return Self::off(n);
        }
        let bases = growing_bases(code, states, facts);
        let (registers, makes) = keys_of(&bases);
        let calls = calls_of(code, states, facts);
        let writes = definitions_of(code, superinstructions);
        let transfer = Transfer {
            calls: &calls,
            makes: &makes,
            writes: &writes,
            registers: &registers,
        };
        let avail = must_available(code, states, registers.len(), |pc, input| {
            transfer.apply(pc, input)
        });
        Self {
            active: !registers.is_empty(),
            registers,
            calls,
            avail,
        }
    }

    /// A table that keys nothing over `len` pcs: the emitter's fallback when a call it cannot summarize is emitted.
    pub(super) fn off(len: usize) -> Self {
        Self {
            active: false,
            registers: Vec::new(),
            calls: BitSet::new(len),
            avail: vec![BitSet::new(0); len],
        }
    }

    /// The keyed registers, sorted.
    pub(super) fn registers(&self) -> &[Register] {
        &self.registers
    }

    /// Whether `register` is keyed: its array's header words are variables (`Key::GrownValues`, `Key::GrownLength`).
    pub(super) fn keyed(&self, register: Register) -> bool {
        self.registers.binary_search(&register).is_ok()
    }

    /// Whether the header words of `register`'s array are its variables' values on entry to `pc`.
    pub(super) fn available(&self, pc: usize, register: Register) -> bool {
        self.registers
            .binary_search(&register)
            .is_ok_and(|key| self.avail[pc].contains(key))
    }

    /// Whether a call the emitter makes at `pc` is one the table kills at.
    pub(super) fn kills_at(&self, pc: usize) -> bool {
        !self.active || self.calls.contains(pc)
    }
}

/// The register each instruction's growing-array access reads or stores through (`growing_base`), by pc.
fn growing_bases(
    code: &[WideInstruction],
    states: &[Option<Vec<Val>>],
    facts: &Facts,
) -> Vec<Option<Register>> {
    (0..code.len())
        .map(|pc| {
            states[pc]
                .as_deref()
                .and_then(|state| growing_base(facts, state, code[pc]))
        })
        .collect()
}

/// The keys of the growing-array accesses (`bases`): their registers, sorted, and for each pc the key it makes.
fn keys_of(bases: &[Option<Register>]) -> (Vec<Register>, Vec<Option<usize>>) {
    let mut registers: Vec<Register> = bases.iter().flatten().copied().collect();
    registers.sort_unstable();
    registers.dedup();
    let makes = bases
        .iter()
        .map(|base| base.and_then(|register| registers.binary_search(&register).ok()))
        .collect();
    (registers, makes)
}

/// The registers each instruction writes, by pc.
fn definitions_of(
    code: &[WideInstruction],
    superinstructions: &[Superinstruction],
) -> Vec<RegisterSet> {
    code.iter()
        .map(|instruction| liveness::definitions(*instruction, superinstructions))
        .collect()
}

/// The instructions that kill every key: a call, and a store that may grow an array (`store_grows`).
fn calls_of(code: &[WideInstruction], states: &[Option<Vec<Val>>], facts: &Facts) -> BitSet {
    BitSet::from_fn(code.len(), |pc| {
        code[pc].op().control_flow_layout() == ControlFlowLayout::Call
            || states[pc]
                .as_deref()
                .is_some_and(|state| store_grows(facts, state, code[pc]))
    })
}

/// What each instruction does to the available keys: a call or a growing store kills all (a store then makes its own
/// key, as its growth edge reloads it); an access makes its key, and a write to a keyed register kills its key after
/// the access (a read whose result overwrites its array does not leave the array available).
struct Transfer<'a> {
    calls: &'a BitSet,
    makes: &'a [Option<usize>],
    writes: &'a [RegisterSet],
    registers: &'a [Register],
}

impl Transfer<'_> {
    fn apply(&self, pc: usize, input: &BitSet) -> BitSet {
        let mut out = if self.calls.contains(pc) {
            BitSet::new(self.registers.len())
        } else {
            input.clone()
        };
        if let Some(key) = self.makes[pc] {
            out.insert(key);
        }
        for register in self.writes[pc].members() {
            let Ok(register) = Register::try_from(register) else {
                continue;
            };
            if let Ok(key) = self.registers.binary_search(&register) {
                out.remove(key);
            }
        }
        out
    }
}

/// The register a growing array's element row reads or stores through, where the array it holds grows (`Val::Array` of
/// a site `facts` grows): the accesses the table keys.
pub(super) fn growing_base(
    facts: &Facts,
    state: &[Val],
    instruction: WideInstruction,
) -> Option<Register> {
    if instruction.op().staged() != Some(Decoder::Element) {
        return None;
    }
    let base = match instruction.op().stores_element() {
        true => instruction.register_b(),
        false => instruction.operand_b().register_index()?,
    };
    match kinds::register(state, base).ok()? {
        Val::Array(function, pc) if facts.grown((function, pc)).is_some() => Some(base),
        _ => None,
    }
}

/// Whether the store at `instruction` may grow the array it writes: a store into a growing array, or into a union of
/// arrays (whose members may grow). A store that may grow kills every key.
fn store_grows(facts: &Facts, state: &[Val], instruction: WideInstruction) -> bool {
    instruction.op().stores_element()
        && match kinds::register(state, instruction.register_b()) {
            Ok(Val::Array(function, pc)) => facts.grown((function, pc)).is_some(),
            Ok(Val::Arrays(_)) => true,
            _ => false,
        }
}
