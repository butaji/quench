//! The loop tier: Cranelift code for a hot loop whose body makes no guest call or collection,
//! entered at its backward jump in compiled execution. Effectful instructions can form
//! exact-PC boundaries: native code writes back its live state and the existing lane runs
//! the instruction and all following semantics.
//!
//! A region is a loop's instructions, header to backward jump, every one of which reads and
//! writes Numbers in registers, depth-0 captures and dense elements of record arrays: it
//! reads present elements, and stores below an array's length or appends at it within the
//! capacity its backing already has.
//! Native code keeps each Number register in an SSA value: an `i32` where every value it
//! takes is one (`representations`), else an `f64`. Registers are the
//! interpreter's state at every instruction boundary the code leaves at, so leaving is
//! writing them back:
//!
//! - entry guards every register the region uses: a Number, or a record array the region
//!   reads (and, for one it writes, a dense array whose backing it alone owns and no
//!   prototype of which holds an index, so a store defines or replaces an own data element);
//!   otherwise nothing runs and the interpreter takes the jump;
//! - a jump out of the region resumes the lane at its target;
//! - an instruction whose operands leave the subset (a hole, a non-Number element, an index
//!   past the length, an integer conversion out of range) exits before its effects, and the
//!   general path executes it;
//! - every backward jump polls host termination, exiting at the jump so the interpreter's
//!   safepoint runs.
//!
//! Native code runs no guest code or collection. A guarded capacity helper can relocate
//! array element storage, refreshing all aliased entry views before native code continues.
//! Collection debt exits with live values restored before the VM can collect. Other effect
//! boundaries exit before their effects.

#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::{
    FieldBase, FieldLayout, FieldLookup, FieldSite, Function, ImmediateLayout, ImmediateRole,
    InstructionField, Op, Operand, OperandKind, Register, WideInstruction,
};
use quench_runtime::compile::liveness::RegisterSet;
use quench_runtime::staged::{DecodeContext, Operation};
use quench_runtime::value::Value;
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise, NumberUnary};

use super::NativeFieldLoad;
use super::typed_ir::Type;
use oxc_ast::ast::UnaryOperator;
use quench_runtime::typed_ir::Representation;

use crate::compiled::tier_policy::{
    MAX_REGION_ARRAYS, MAX_REGION_CAPTURES, MAX_REGION_FIELD_STORES, MAX_REGION_FIELDS,
    MAX_REGION_INSTRUCTIONS, MAX_REGION_REGISTERS,
};

#[path = "osr_loop/function.rs"]
pub(crate) mod function;
#[path = "osr_loop/inline_calls.rs"]
mod inline_calls;
#[path = "osr_loop/inlining.rs"]
pub(crate) mod inlining;
#[path = "osr_loop/iteration.rs"]
pub(crate) mod iteration;
#[path = "osr_loop/lifetime.rs"]
pub(crate) mod lifetime;
#[path = "osr_loop/receivers.rs"]
pub(crate) mod receivers;
#[path = "osr_loop/stores.rs"]
mod stores;
pub(crate) use inline_calls::inline_region;
#[path = "osr_loop/helpers.rs"]
mod helpers;
pub(crate) use helpers::*;
#[path = "osr_loop/tagged.rs"]
mod tagged;
pub(crate) use tagged::*;
#[path = "osr_loop/inline_helpers.rs"]
mod inline_helpers;
pub(crate) use inline_helpers::*;
#[path = "osr_loop/loop_ops.rs"]
mod loop_ops;
pub(crate) use loop_ops::*;
#[path = "osr_loop/admission.rs"]
mod admission;
pub(crate) use admission::*;
#[path = "osr_loop/roles.rs"]
mod roles;
pub(crate) use roles::*;
#[path = "osr_loop/checks.rs"]
mod checks;
pub(crate) use checks::*;
#[path = "osr_loop/admission_rows.rs"]
mod admission_rows;
pub(crate) use admission_rows::*;
#[path = "osr_loop/webs_flow.rs"]
mod webs_flow;
use stores::{admit_binding_store, admit_stored, admitted_store, stores_binding};
pub(crate) use webs_flow::*;

pub(crate) use quench_runtime::vm::engine_types::ArrayUse;

pub(crate) use quench_runtime::vm::engine_types::LoopRegion;

#[quench_macros::ext(LoopRegionOps1)]
impl LoopRegion {
    /// The function's full decoded code, which a loop unit keeps so its PCs stay the
    /// function's; only `header..=backedge` lowers.
    pub(crate) fn instructions(&self) -> &[WideInstruction] {
        &self.instructions
    }
    /// The Number constant the region reads at pool index `index`.
    pub(crate) fn number_constant(&self, index: usize) -> Option<f64> {
        self.constants.get(&index).copied()
    }
    /// The registers the region treats as Numbers.
    pub(crate) fn number_registers(&self) -> &[Register] {
        &self.numbers
    }
    /// The cached field reads, by offset from the header: the lane specializer's field
    /// sites, mapped from the observation's descriptors.
    pub(crate) fn field_reads(&self) -> &std::collections::BTreeMap<u32, usize> {
        &self.field_reads
    }

    /// Whether native code reads the heap itself, through the entry's heap views
    /// (`LoopEntry::push_native_heap`): a dynamic field read or a dynamic array.
    pub(crate) fn reads_heap_natively(&self) -> bool {
        !self.dynamic_field_reads.is_empty() || !self.dynamic_arrays.is_empty()
    }

    pub(crate) fn is_dynamic_field(&self, index: usize) -> bool {
        self.dynamic_field_reads
            .values()
            .any(|field| *field == index)
    }

    /// Whether field `index` is a dynamic read through a register the loop defines or that is
    /// dead at the header: at entry that register holds no value of the loop's (it may name a
    /// dead record), so the entry seeds the field's placeholder without reading through it.
    pub(crate) fn seeds_without_receiver(&self, index: usize) -> bool {
        let Some(FieldUse {
            receiver: FieldReceiver::Register(register),
            ..
        }) = self.fields.get(index)
        else {
            return false;
        };
        self.is_dynamic_field(index)
            && (!self.is_live(self.header, *register)
                || self
                    .instructions
                    .get(self.header as usize..=self.backedge as usize)
                    .is_some_and(|code| {
                        code.iter()
                            .any(|instruction| instruction.defined_register() == Some(*register))
                    }))
    }

    pub(crate) fn writes_fields(&self) -> bool {
        !self.field_store_sites.is_empty() || !self.dynamic_field_stores.is_empty()
    }

    /// The write contract checked by typed verification and admitted before pointer exposure.
    pub(crate) fn field_store_type(&self, store: &FieldStore) -> Type {
        if self.fields.iter().any(|field| store.matches(field)) {
            Type::NUMBER
        } else {
            Type::ANY
        }
    }
}

pub(crate) use quench_runtime::vm::engine_types::RegionRejection;

pub(crate) use quench_runtime::vm::engine_types::RegionAnalysisFailure;

/// What a plain region does at a call whose callee a field read gives (a method call): leave
/// the loop to the inliner, which makes its region once the site is hot (a call boundary,
/// `RegionAnalysisFailure::is_call_boundary`), or leave at the call as at any other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MethodCalls {
    Inliner,
    Exit,
}

impl MethodCalls {
    /// Whether a region with call receivers `objects` (an inlining one, which leaves at a
    /// call it kept) leaves its method calls to the inliner.
    fn inlined(self, objects: &std::collections::BTreeSet<Register>) -> bool {
        self == Self::Inliner && objects.is_empty()
    }
}

#[quench_macros::ext(RegionAnalysisFailureOps1)]
impl RegionAnalysisFailure {
    fn at(reason: RegionRejection, header: u32, offset: usize) -> Self {
        Self {
            reason,
            pc: header.saturating_add(u32::try_from(offset).unwrap_or(u32::MAX)),
        }
    }
}

pub(crate) use quench_runtime::vm::engine_types::FieldReceiver;

use quench_runtime::vm::engine_types::FieldPath;

#[quench_macros::ext(FieldPathOps1)]
impl FieldPath {
    /// Whether the two paths read one value in a region, which writes no field: the same
    /// root and names, whichever caches answer them.
    fn reads_as(&self, other: &FieldPath) -> bool {
        self.root == other.root
            && self
                .steps
                .iter()
                .map(|step| step.0)
                .eq(other.steps.iter().map(|step| step.0))
    }
}

/// Whether `instruction` reads a field named `atom` at any step: its own name, or one of its nested
/// site's (`this.state.pos` reads `state`, then `pos`). A region store of the name must see such a
/// read too, or the read keeps its entry snapshot past the store (Babylon's `skipLineComment` read
/// `this.state.pos` stale after `++this.state.pos` in u-jit and ran past the line's end).
fn reads_name(
    instruction: WideInstruction,
    sites: &[FieldSite],
    atom: quench_runtime::bytecode::Atom,
) -> bool {
    quench_runtime::staged::reads_named_field(instruction.op())
        && match instruction.field_lookup() {
            Some(FieldLookup::Atom { atom: read, .. }) => read == atom,
            Some(FieldLookup::Site(index)) => sites.get(index).is_none_or(|site| {
                site.first.0 == atom
                    || site.second.is_some_and(|(read, _)| read == atom)
                    || site.sink.is_some_and(|(read, _)| read == atom)
            }),
            None => false,
        }
}

/// The base a `GetField` reads its first field from, its own or its nested site's.
fn field_base(instruction: WideInstruction, sites: &[FieldSite]) -> Option<FieldBase> {
    match instruction.field_lookup()? {
        FieldLookup::Atom { base, .. } => Some(base),
        FieldLookup::Site(index) => Some(sites.get(index)?.base),
    }
}

/// The path a `GetField` reads, a register base that `held` names (`held_registers`) read
/// through the path that gave it its value; a nested site (`FieldLookup::Site`) is its steps.
fn field_path(
    instruction: WideInstruction,
    sites: &[FieldSite],
    held: &std::collections::BTreeMap<Register, FieldPath>,
) -> Option<FieldPath> {
    (quench_runtime::staged::reads_named_field(instruction.op())
        && instruction.result_flags() == 0)
        .then_some(())?;
    let from = |base: FieldBase| -> Option<FieldPath> {
        if base == FieldBase::THIS {
            return Some(FieldPath {
                root: FieldReceiver::This,
                steps: Vec::new(),
            });
        }
        let register = base.register_index()?;
        Some(held.get(&register).cloned().unwrap_or(FieldPath {
            root: FieldReceiver::Register(register),
            steps: Vec::new(),
        }))
    };
    match instruction.field_lookup()? {
        FieldLookup::Atom {
            atom,
            base,
            cache_site,
        } => {
            let mut path = from(base)?;
            path.steps.push((atom, cache_site));
            Some(path)
        }
        FieldLookup::Site(index) => {
            let site = sites.get(index)?;
            site.sink.is_none().then_some(())?;
            let mut path = from(site.base)?;
            path.steps.push(site.first);
            path.steps.extend(site.second);
            Some(path)
        }
    }
}

/// The index in `fields` of the field whose value `path` reads, adding each step the
/// fields lack after the one it reads from: every step but the last is a receiver, so
/// tagged, and the last is `tagged` as its read's result.
fn intern_field(fields: &mut Vec<FieldUse>, path: &FieldPath, tagged: bool) -> usize {
    let mut receiver = path.root;
    let mut index = usize::MAX;
    for (step, (atom, cache_site)) in path.steps.iter().copied().enumerate() {
        let tagged = tagged || step + 1 < path.steps.len();
        index = match fields.iter().position(|field| {
            field.receiver == receiver && field.atom == atom && field.tagged == tagged
        }) {
            Some(index) => index,
            None => {
                fields.push(FieldUse {
                    receiver,
                    atom,
                    cache_site,
                    tagged,
                });
                fields.len() - 1
            }
        };
        receiver = FieldReceiver::Field(index);
    }
    index
}

/// The registers a region reads as objects (`object_reads`, and `objects`) that hold a
/// field's value at every read: each definition of one in the region is a `GetField` of
/// one path, and none is live at the header (`header_live`), so every read follows a
/// definition. As the region writes no field, the value is the one the path reads at
/// entry. With no liveness, none is. Each register holding a capture's value
/// (`receivers::captured`) comes too, rooted at the capture with no steps.
fn held_registers(
    instructions: &[WideInstruction],
    sites: &[FieldSite],
    header_live: Option<RegisterSet>,
    objects: &std::collections::BTreeSet<Register>,
) -> std::collections::BTreeMap<Register, FieldPath> {
    let Some(header_live) = header_live else {
        return std::collections::BTreeMap::new();
    };
    // A register holding a capture's value roots the paths read through it, with no steps.
    let held = receivers::captured(instructions, header_live);
    let pending = field_candidates(instructions, objects, header_live);
    settle(instructions, sites, held, pending)
}

/// The registers `held_registers` decides: object reads and objects not live at the header, each defined in the region only
/// by a `GetField`.
fn field_candidates(
    instructions: &[WideInstruction],
    objects: &std::collections::BTreeSet<Register>,
    header_live: RegisterSet,
) -> std::collections::BTreeSet<Register> {
    instructions
        .iter()
        .copied()
        .filter_map(object_reads)
        .chain(objects.iter().copied())
        .filter(|register| {
            !quench_runtime::compile::liveness::register_in(header_live, usize::from(*register))
                && definitions_of(instructions, *register).next().is_some()
                && definitions_of(instructions, *register)
                    .all(|instruction| quench_runtime::staged::reads_named_field(instruction.op()))
        })
        .collect()
}

/// Decides each pending register in rounds, until a round decides none; a register decided with a path joins `held`.
fn settle(
    instructions: &[WideInstruction],
    sites: &[FieldSite],
    mut held: std::collections::BTreeMap<Register, FieldPath>,
    mut pending: std::collections::BTreeSet<Register>,
) -> std::collections::BTreeMap<Register, FieldPath> {
    loop {
        let decided: Vec<(Register, Option<FieldPath>)> = pending
            .iter()
            .copied()
            .filter_map(|register| {
                decide_path(instructions, sites, &held, &pending, register)
                    .map(|path| (register, path))
            })
            .collect();
        if decided.is_empty() {
            return held;
        }
        for (register, path) in decided {
            pending.remove(&register);
            if let Some(path) = path {
                held.insert(register, path);
            }
        }
    }
}

/// The instructions that define `register` as a Number.
fn definitions_of(
    instructions: &[WideInstruction],
    register: Register,
) -> impl Iterator<Item = WideInstruction> + '_ {
    instructions
        .iter()
        .copied()
        .filter(move |instruction| number_definition(*instruction) == Some(register))
}

/// The path a pending register's definitions all read, as `held_registers` decides it: `None` where the register is not
/// decided yet (no definition, or one waiting on another pending register), else `Some` of the path, if they agree on one.
/// A path through a register still pending waits for it; a register whose definitions read different paths, or wait on one
/// another, holds no field.
fn decide_path(
    instructions: &[WideInstruction],
    sites: &[FieldSite],
    held: &std::collections::BTreeMap<Register, FieldPath>,
    pending: &std::collections::BTreeSet<Register>,
    register: Register,
) -> Option<Option<FieldPath>> {
    let mut paths = Vec::new();
    for instruction in definitions_of(instructions, register) {
        let waits = field_base(instruction, sites).and_then(FieldBase::register_index);
        if waits.is_some_and(|base| pending.contains(&base)) {
            paths.clear();
            break;
        }
        paths.push(field_path(instruction, sites, held));
    }
    if paths.is_empty() {
        return None;
    }
    let first = paths[0].clone();
    let one = first.as_ref().filter(|first| {
        paths
            .iter()
            .all(|path| path.as_ref().is_some_and(|path| path.reads_as(first)))
    });
    Some(one.cloned())
}

pub(crate) use quench_runtime::vm::engine_types::FieldUse;

pub(crate) use quench_runtime::vm::engine_types::FieldStore;

#[quench_macros::ext(FieldStoreOps1)]
impl FieldStore {
    fn matches(&self, field: &FieldUse) -> bool {
        field.receiver == self.receiver && field.atom == self.atom
    }
}

use quench_runtime::vm::engine_types::IdentityBranch;

#[quench_macros::ext(LoopRegionOps2)]
impl LoopRegion {
    fn entry_count(&self) -> usize {
        self.numbers.len() + self.tagged.len()
    }

    fn entry_register(&self, index: usize) -> Option<Register> {
        self.numbers
            .get(index)
            .or_else(|| self.tagged.get(index.saturating_sub(self.numbers.len())))
            .copied()
    }

    /// The cache sites of the stores whose receiver the region redefines.
    pub(crate) fn dynamic_store_sites(&self) -> impl Iterator<Item = u16> + '_ {
        self.dynamic_field_stores.values().map(|&(_, site)| site)
    }

    pub(crate) fn entry_registers(&self) -> impl Iterator<Item = Register> + '_ {
        self.numbers.iter().chain(&self.tagged).copied()
    }

    /// Whether the interpreter may read `register` resuming at `pc` before writing it; every
    /// register is, where liveness does not cover the function.
    pub(crate) fn is_live(&self, pc: u32, register: Register) -> bool {
        let Some(live) = &self.live else {
            return true;
        };
        // An inlining region's liveness is by its own PCs, from the header.
        let index = if self.inlining.is_some() {
            (pc - self.header) as usize
        } else {
            pc as usize
        };
        live.is_live(index, register)
    }

    /// The byte offset in the entry record of the element pointer, length and capacity of the array
    /// `register` holds throughout the region, when the entry pushes one for it.
    pub(crate) fn array_entry_offset(&self, register: Register) -> Option<u64> {
        let k = self
            .arrays
            .iter()
            .position(|array| array.register == register)?;
        Some(
            ((field_word(self, self.fields.len()) + k * ARRAY_WORDS) * std::mem::size_of::<u64>())
                as u64,
        )
    }

    /// The field whose value `register` holds at every read, when it is one the region
    /// writes only with that field's reads (`held_registers`).
    pub(crate) fn held_field(&self, register: Register) -> Option<usize> {
        self.held.get(&register).map(|(_, index)| *index)
    }
}

#[quench_macros::ext(InliningOps1)]
impl Inlining {
    /// The registers past the caller's that the inlined frames occupy: the scratch window a leave
    /// inside one writes and reads (`LoopEntry::scratch_address`, `LoopEntry::scratch_value`).
    pub(crate) fn window(&self) -> usize {
        super::frames_window(
            self.frames
                .iter()
                .map(|frame| (frame.base, frame.registers)),
            self.caller_registers,
        )
    }
}
