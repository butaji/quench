//! Case chains, derived once as the lane view is: the chain a `switch` over `const` globals
//! compiles to, `LoadName t_k, case_k; JumpBinaryFalse(!==) disc, t_k -> body_k` per case, and
//! the table of its case values its head record selects by (`case_chain_head`).
//!
//! Every case value is compared by identity (`Vm::identity_comparable`), so `disc === case_k`
//! is the equality of their bits, and one hash of the discriminant finds the first case it
//! matches. An initialized `const` global keeps its value, so a table read in the realm a body
//! runs in stays exact; the binding keeps the value alive, so no other value takes its bits.
use super::*;
use crate::dispatch_fast::rewrite;
use quench_runtime::bytecode::{Atom, REGISTER_MASK};
use quench_runtime::compile::liveness::{RegisterMasks, register_dead};
use quench_runtime::staged::meaning::performed;
use quench_runtime::staged::meaning_facts as facts;
use quench_runtime::staged::{Comparison, case_select::CaseSelect};
use std::hash::Hasher;

/// Shorter chains select as fast through their records.
const MIN_CASES: usize = 4;
/// Runs a chain whose table is not built yet takes through its records before it stands down.
pub(super) const MAX_PENDING_RUNS: u32 = 64;
/// No table entry: the slot's case.
const EMPTY: u32 = u32::MAX;
/// A case is its load and its compare.
const CASE_RECORDS: usize = 2;
/// Slots per case: a half-full table ends a probe within a few slots.
const SLOTS_PER_CASE: usize = 2;

/// A chain of identity cases (`case_chain_head`).
pub(crate) struct CaseChain {
    /// The discriminant register each compare reads.
    pub(super) disc: u16,
    /// The register each case's value is loaded into, where a target may read it; none where
    /// liveness proves every one dead at every target.
    temps: Box<[u16]>,
    /// Each case's binding.
    atoms: Box<[Atom]>,
    /// Each case's body, then the record after the chain, as a distance in records from the head.
    targets: Box<[isize]>,
    /// The head record's own row, which runs where the chain selects nothing.
    pub(super) original: std::cell::Cell<LaneRow>,
    table: std::cell::UnsafeCell<Table>,
    pub(super) pending: std::cell::Cell<u32>,
}

/// The cases' values, hashed by their bits, as read in one realm.
#[derive(Default)]
struct Table {
    /// The global of the realm the values were read in; `None` before the first build.
    realm: Option<Value>,
    /// Per slot, a case value's bits and its case (`EMPTY` for none).
    slots: Box<[(u64, u32)]>,
    /// Each case's value.
    values: Box<[Value]>,
}

/// One case: its compared register, its loaded register, its binding and its body.
struct Case {
    disc: u16,
    temp: u16,
    atom: Atom,
    target: usize,
}

#[inline]
fn slot_of(bits: u64, mask: usize) -> usize {
    let mut hash = rustc_hash::FxHasher::default();
    hash.write_u64(bits);
    hash.finish() as usize & mask
}

/// Whether `instruction` reads a binding by name, as each case's load does.
#[inline]
fn reads_name(instruction: WideInstruction) -> bool {
    matches!(
        quench_runtime::staged::name_load(instruction.op()),
        Some(quench_runtime::staged::NameLoad::Read)
    )
}

/// The case whose load is at `pc`: a by-name read, then a `!==` jump comparing the loaded
/// register with another.
fn case_at(decoded: &[WideInstruction], pc: usize) -> Option<Case> {
    let load = *decoded.get(pc).filter(|&&load| reads_name(load))?;
    let (atom, _) = facts::loaded_name_site(load)?;
    let test = *decoded.get(pc + 1)?;
    let (comparison, left, right) = facts::compared_operands(performed(test).as_ref())?;
    let strict_inequality = Comparison::Equality { strict: true, negated: true };
    let temp = load.a();
    if comparison != strict_inequality || temp > REGISTER_MASK {
        return None;
    }
    // `===` is symmetric.
    let disc = match (left.register_index()?, right.register_index()?) {
        (disc, compared) | (compared, disc) if compared == temp => disc,
        _ => return None,
    };
    let target = facts::compare_jump_target(test)?;
    (disc != temp).then_some(Case {
        disc,
        temp,
        atom: atom as Atom,
        target,
    })
}

/// The cases from `head` that compare one discriminant, none of them entered but through the
/// one before (`entered_records`); and the record after the last.
fn cases_from(
    decoded: &[WideInstruction],
    head: usize,
    entered: &InstructionSet,
) -> (Vec<Case>, usize) {
    let mut cases: Vec<Case> = Vec::new();
    let mut pc = head;
    while let Some(case) = case_at(decoded, pc) {
        let joins = cases.first().is_none_or(|first| first.disc == case.disc && !entered.contains(pc));
        if !joins || entered.contains(pc + 1) {
            break;
        }
        cases.push(case);
        pc += CASE_RECORDS;
    }
    (cases, pc)
}

/// Whether some target may read a case's loaded register: `live` proves none live at any.
fn targets_read(targets: &[usize], temps: &[u16], live: Option<&RegisterMasks>) -> bool {
    live.is_none_or(|live| {
        targets.iter().any(|&target| {
            live.get(target).is_none_or(|live| {
                temps
                    .iter()
                    .any(|&temp| !register_dead(live, usize::from(temp)))
            })
        })
    })
}

impl CaseChain {
    /// The chain whose first record is `head`, if `decoded` has one there, and the record after it.
    fn at(
        decoded: &[WideInstruction],
        head: usize,
        entered: &InstructionSet,
        live: Option<&RegisterMasks>,
    ) -> Option<(Self, usize)> {
        let (cases, end) = cases_from(decoded, head, entered);
        if cases.len() < MIN_CASES {
            return None;
        }
        let mut targets: Vec<usize> = cases.iter().map(|case| case.target).collect();
        targets.push(end);
        // A selected target starts its records with no carried accumulator, as a taken jump's
        // does where its predecessor produces none (`row_produces`).
        if targets
            .iter()
            .any(|&target| target == 0 || lane_frame::row_produces(decoded[target - 1].op()))
        {
            return None;
        }
        let temps: Vec<u16> = cases.iter().map(|case| case.temp).collect();
        let read = targets_read(&targets, &temps, live);
        let chain = Self {
            disc: cases[0].disc,
            temps: if read { temps.into() } else { Box::default() },
            atoms: cases.iter().map(|case| case.atom).collect(),
            targets: targets.iter().map(|&target| target as isize - head as isize).collect(),
            original: std::cell::Cell::new(lane_row!(exit_lane)),
            table: std::cell::UnsafeCell::default(),
            pending: std::cell::Cell::new(0),
        };
        Some((chain, end))
    }

    /// The distance from the head to the record `case` continues at (past the chain for none).
    #[inline]
    pub(super) fn target(&self, case: usize) -> isize {
        self.targets[case]
    }
}

/// A chain's selection over the running VM and registers (`step_case_select_of`).
pub(crate) struct ChainStage<'a> {
    pub(super) chain: &'a CaseChain,
    pub(super) vm: &'a Vm,
    pub(super) r: Registers,
}

impl CaseSelect for ChainStage<'_> {
    type Value = Value;

    #[inline]
    fn discriminant(&self) -> Value {
        self.r.get(self.chain.disc)
    }

    #[inline]
    fn values_current(&self) -> bool {
        // SAFETY: the chain is its view's, which runs on this thread; no reference into the table
        // outlives a call of this stage.
        unsafe { (*self.chain.table.get()).realm == Some(self.vm.realm.globals) }
    }

    fn read_values(&mut self) -> bool {
        self.chain.build(self.vm)
    }

    #[inline]
    fn first_identical(&self, value: Value) -> usize {
        // SAFETY: as `values_current`, past a current table.
        let table = unsafe { &*self.chain.table.get() };
        let bits = value.to_bits();
        let mask = table.slots.len() - 1;
        let mut slot = slot_of(bits, mask);
        loop {
            // SAFETY: masking indexes the nonempty power-of-two slots.
            let (key, case) = unsafe { *table.slots.get_unchecked(slot) };
            if case == EMPTY {
                return self.chain.atoms.len();
            }
            if key == bits {
                return case as usize;
            }
            slot = (slot + 1) & mask;
        }
    }

    #[inline]
    fn load_through(&mut self, case: usize) {
        // SAFETY: as `first_identical`.
        let values = unsafe { &(*self.chain.table.get()).values };
        for (&temp, &value) in self.chain.temps.iter().zip(values.iter()).take(case + 1) {
            self.r.set(temp, value);
        }
    }
}

impl CaseChain {
    /// Reads every case's value in the running realm into the table: whether each is an
    /// initialized `const` binding compared by identity.
    #[inline(never)]
    fn build(&self, vm: &Vm) -> bool {
        let values: Option<Box<[Value]>> = self
            .atoms
            .iter()
            .map(|&atom| vm.global_const(atom).ok().filter(|&value| vm.identity_comparable(value)))
            .collect();
        let Some(values) = values else {
            return false;
        };
        let slots = hashed_slots(&values);
        // SAFETY: as `select`; no reference into the table is live.
        unsafe {
            *self.table.get() = Table {
                realm: Some(vm.realm.globals),
                slots,
                values,
            };
        }
        true
    }
}

/// The open-addressed slots of `values` by their bits; a repeated value keeps its first case,
/// as the compares select it.
fn hashed_slots(values: &[Value]) -> Box<[(u64, u32)]> {
    let capacity = (values.len() * SLOTS_PER_CASE).next_power_of_two();
    let mut slots = vec![(0, EMPTY); capacity].into_boxed_slice();
    for (case, value) in values.iter().enumerate() {
        let bits = value.to_bits();
        let mut slot = slot_of(bits, capacity - 1);
        while slots[slot].1 != EMPTY && slots[slot].0 != bits {
            slot = (slot + 1) & (capacity - 1);
        }
        if slots[slot].1 == EMPTY {
            slots[slot] = (bits, case as u32);
        }
    }
    slots
}

/// Gives each case chain of a body whose names resolve statically (a Wasm body has none) its head row
/// (`case_chain_head`), holding the chain in the head record's `mode`, which a `LoadName` row
/// does not read. Runs last, so the head keeps its final row as the chain's original.
pub(crate) fn install_case_chains(
    (decoded, function, entered): (&[WideInstruction], &Function, &InstructionSet),
    live: Option<&RegisterMasks>,
    records: &mut [RecordDraft],
) -> Vec<Box<CaseChain>> {
    if function.has_dynamic_scope_access() {
        return Vec::new();
    }
    let mut chains = Vec::new();
    let mut head = 0;
    while head < decoded.len() {
        let found = reads_name(decoded[head]).then(|| CaseChain::at(decoded, head, entered, live));
        let Some((chain, end)) = found.flatten() else {
            head += 1;
            continue;
        };
        if records[head].mode == 0 {
            chain.original.set(records[head].row());
            let chain = Box::new(chain);
            records[head].mode = std::ptr::from_ref::<CaseChain>(&chain) as u64;
            rewrite::draft(&mut records[head], lane_row!(case_chain_head));
            chains.push(chain);
        }
        head = end;
    }
    chains
}

/// `requicken_at` of the record `ip`, whose row is `current`, where it holds a chain: its own row
/// becomes `row`, and the record keeps the chain. `false` for any other record.
///
/// # Safety
/// As `requicken_at`.
#[inline]
pub(crate) unsafe fn requicken_chain(current: LaneRow, ip: Ip, row: LaneRow) -> bool {
    let holds = current.kind() == lane_row!(case_chain_head).kind();
    if holds {
        // SAFETY: a record holding the head names its view's live chain (`install_case_chains`).
        unsafe { &*((*ip).mode as *const CaseChain) }.original.set(row);
    }
    holds
}
