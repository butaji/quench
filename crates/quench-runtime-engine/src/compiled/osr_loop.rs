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
    FieldBase, FieldLayout, FieldLookup, FieldSite, Function, ImmediateLayout, ImmediateRole, InstructionField, Op, Operand,
    OperandKind, Register, WideInstruction,
};
use quench_runtime::compile::liveness::RegisterSet;
use quench_runtime::value::Value;
use quench_runtime::staged::{DecodeContext, Operation};
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise, NumberUnary};

use super::typed_ir::Type;
use quench_runtime::typed_ir::Representation;
use super::NativeFieldLoad;
use oxc_ast::ast::UnaryOperator;

use crate::compiled::tier_policy::{MAX_REGION_INSTRUCTIONS, MAX_REGION_REGISTERS, MAX_REGION_ARRAYS, MAX_REGION_CAPTURES, MAX_REGION_FIELDS, MAX_REGION_FIELD_STORES};

#[path = "osr_loop/inlining.rs"]
pub(crate) mod inlining;
#[path = "osr_loop/function.rs"]
pub(crate) mod function;
#[path = "osr_loop/iteration.rs"]
pub(crate) mod iteration;
#[path = "osr_loop/receivers.rs"]
pub(crate) mod receivers;
#[path = "osr_loop/lifetime.rs"]
pub(crate) mod lifetime;
#[path = "osr_loop/stores.rs"]
mod stores;
use stores::{admit_binding_store, admit_stored, admitted_store, stores_binding};

pub(crate) use quench_runtime::vm::engine_types::ArrayUse;

pub(crate) use quench_runtime::vm::engine_types::LoopRegion;

#[quench_macros::ext(LoopRegionOps1)]
impl LoopRegion {
    /// The function's full decoded code, which a loop unit keeps so its PCs stay the
    /// function's; only `header..=backedge` lowers.
    pub(crate) fn instructions(&self) -> &[WideInstruction] { &self.instructions }
    /// The Number constant the region reads at pool index `index`.
    pub(crate) fn number_constant(&self, index: usize) -> Option<f64> { self.constants.get(&index).copied() }
    /// The registers the region treats as Numbers.
    pub(crate) fn number_registers(&self) -> &[Register] { &self.numbers }
    /// The cached field reads, by offset from the header: the lane specializer's field
    /// sites, mapped from the observation's descriptors.
    pub(crate) fn field_reads(&self) -> &std::collections::BTreeMap<u32, usize> { &self.field_reads }


    /// Whether native code reads the heap itself, through the entry's heap views
    /// (`LoopEntry::push_native_heap`): a dynamic field read or a dynamic array.
    pub(crate) fn reads_heap_natively(&self) -> bool {
        !self.dynamic_field_reads.is_empty() || !self.dynamic_arrays.is_empty()
    }



    pub(crate) fn is_dynamic_field(&self, index: usize) -> bool {
        self.dynamic_field_reads.values().any(|field| *field == index)
    }

    /// Whether field `index` is a dynamic read through a register the loop defines or that is
    /// dead at the header: at entry that register holds no value of the loop's (it may name a
    /// dead record), so the entry seeds the field's placeholder without reading through it.
    pub(crate) fn seeds_without_receiver(&self, index: usize) -> bool {
        let Some(FieldUse { receiver: FieldReceiver::Register(register), .. }) = self.fields.get(index) else { return false };
        self.is_dynamic_field(index)
            && (!self.is_live(self.header, *register)
                || self.instructions.get(self.header as usize..=self.backedge as usize)
                    .is_some_and(|code| code.iter().any(|instruction| instruction.defined_register() == Some(*register))))
    }

    pub(crate) fn writes_fields(&self) -> bool {
        !self.field_store_sites.is_empty() || !self.dynamic_field_stores.is_empty()
    }

    /// The write contract checked by typed verification and admitted before pointer exposure.
    pub(crate) fn field_store_type(&self, store: &FieldStore) -> Type {
        if self.fields.iter().any(|field| store.matches(field)) { Type::NUMBER }
        else { Type::ANY }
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
        Self { reason, pc: header.saturating_add(u32::try_from(offset).unwrap_or(u32::MAX)) }
    }
}

pub(crate) use quench_runtime::vm::engine_types::FieldReceiver;

use quench_runtime::vm::engine_types::FieldPath;

#[quench_macros::ext(FieldPathOps1)]
impl FieldPath {
    /// Whether the two paths read one value in a region, which writes no field: the same
    /// root and names, whichever caches answer them.
    fn reads_as(&self, other: &FieldPath) -> bool {
        self.root == other.root && self.steps.iter().map(|step| step.0).eq(other.steps.iter().map(|step| step.0))
    }
}

/// Whether `instruction` reads a field named `atom` at any step: its own name, or one of its nested
/// site's (`this.state.pos` reads `state`, then `pos`). A region store of the name must see such a
/// read too, or the read keeps its entry snapshot past the store (Babylon's `skipLineComment` read
/// `this.state.pos` stale after `++this.state.pos` in u-jit and ran past the line's end).
fn reads_name(instruction: WideInstruction, sites: &[FieldSite], atom: quench_runtime::bytecode::Atom) -> bool {
    quench_runtime::staged::reads_named_field(instruction.op()) && match instruction.field_lookup() {
        Some(FieldLookup::Atom { atom: read, .. }) => read == atom,
        Some(FieldLookup::Site(index)) => sites.get(index).is_none_or(|site| {
            site.first.0 == atom || site.second.is_some_and(|(read, _)| read == atom) || site.sink.is_some_and(|(read, _)| read == atom)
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
    (quench_runtime::staged::reads_named_field(instruction.op()) && instruction.result_flags() == 0).then_some(())?;
    let from = |base: FieldBase| -> Option<FieldPath> {
        if base == FieldBase::THIS {
            return Some(FieldPath { root: FieldReceiver::This, steps: Vec::new() });
        }
        let register = base.register_index()?;
        Some(held.get(&register).cloned().unwrap_or(FieldPath { root: FieldReceiver::Register(register), steps: Vec::new() }))
    };
    match instruction.field_lookup()? {
        FieldLookup::Atom { atom, base, cache_site } => {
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
        index = match fields
            .iter()
            .position(|field| field.receiver == receiver && field.atom == atom && field.tagged == tagged)
        {
            Some(index) => index,
            None => {
                fields.push(FieldUse { receiver, atom, cache_site, tagged });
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
    let Some(header_live) = header_live else { return std::collections::BTreeMap::new() };
    // A register holding a capture's value roots the paths read through it, with no steps.
    let mut held = receivers::captured(instructions, header_live);
    let mut pending: std::collections::BTreeSet<Register> = instructions
        .iter()
        .copied()
        .filter_map(object_reads)
        .chain(objects.iter().copied())
        .filter(|register| {
            !quench_runtime::compile::liveness::register_in(header_live, usize::from(*register))
                && definitions_of(instructions, *register).next().is_some()
                && definitions_of(instructions, *register).all(|instruction| quench_runtime::staged::reads_named_field(instruction.op()))
        })
        .collect();
    loop {
        let decided: Vec<(Register, Option<FieldPath>)> = pending
            .iter()
            .copied()
            .filter_map(|register| decide_path(instructions, sites, &held, &pending, register).map(|path| (register, path)))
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
fn definitions_of(instructions: &[WideInstruction], register: Register) -> impl Iterator<Item = WideInstruction> + '_ {
    instructions.iter().copied().filter(move |instruction| number_definition(*instruction) == Some(register))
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
    let one = first.as_ref().filter(|first| paths.iter().all(|path| path.as_ref().is_some_and(|path| path.reads_as(first))));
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

/// Whether `instruction` is a comparison branch (`JumpBinaryFalse`), by its staged decode.
fn comparison_jump(instruction: WideInstruction) -> bool {
    // merge: kept as a helper because several admission arms test it; it now asks the staged query.
    quench_runtime::staged::compare_jump(instruction.op())
}

/// A nullish comparison branch that can be emitted from the tagged value word. Strict
/// identity compares one constant. Loose equality against null or undefined matches either
/// nullish value; Abstract Equality does not coerce an object when the other operand is null.
fn identity_branch(instruction: WideInstruction, constants: &[Value]) -> Option<IdentityBranch> {
    if !quench_runtime::staged::compare_jump(instruction.op()) {
        return None;
    }
    quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field())?;
    let (register, constant) = match (instruction.operand_b().kind()?, instruction.operand_c().kind()?) {
        (OperandKind::Register, OperandKind::Constant) => (
            instruction.operand_b().payload(),
            *constants.get(usize::from(instruction.operand_c().payload()))?,
        ),
        (OperandKind::Constant, OperandKind::Register) => (
            instruction.operand_c().payload(),
            *constants.get(usize::from(instruction.operand_b().payload()))?,
        ),
        _ => return None,
    };
    let nullish_constant = constant.is_null() || constant.is_undefined();
    nullish_constant.then_some(IdentityBranch { register })
}

/// The register and constant index of a strict (in)equality jump of a register and a constant that is
/// no Number (`=== "o"`): the value a string the region compares holds by its identity or its units,
/// which its tagged word carries (`admit`, `tagged_registers_with_failure`).
fn strict_constant_test(instruction: WideInstruction, constants: &[Value]) -> Option<(Register, usize)> {
    if !comparison_jump(instruction)
        || !quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field()).is_some_and(|(strict, _)| strict)
    {
        return None;
    }
    let (register, index) = match (instruction.operand_b().kind()?, instruction.operand_c().kind()?) {
        (OperandKind::Register, OperandKind::Constant) => (instruction.operand_b().payload(), instruction.operand_c().payload()),
        (OperandKind::Constant, OperandKind::Register) => (instruction.operand_c().payload(), instruction.operand_b().payload()),
        _ => return None,
    };
    let index = usize::from(index);
    constants.get(index)?.as_number().is_none().then_some((register, index))
}

/// Whether `register` has definitions in `instructions` and every one is a `load`, which may
/// give an object, or a move of a register only such loads define (`const p = a[i]; p.x`: the
/// element read's register reaches the receiver through a `Move`) or of an entry value.
fn loads_alone_define(instructions: &[WideInstruction], register: Register, load: fn(WideInstruction) -> bool) -> bool {
    loads_define(instructions, register, load, &mut Vec::new())
}

/// `loads_alone_define`, through the moves not yet `followed`.
fn loads_define(instructions: &[WideInstruction], register: Register, load: fn(WideInstruction) -> bool, followed: &mut Vec<Register>) -> bool {
    if followed.contains(&register) {
        return false;
    }
    followed.push(register);
    let mut definitions = instructions.iter().filter(|candidate| candidate.defined_register() == Some(register)).peekable();
    definitions.peek().is_some() && definitions.all(|definition| load(*definition)
        || (matches!(crate::compiled::decoded(*definition), Some(quench_runtime::staged::Operation::Move { .. })) && moved_from_load(instructions, definition.register_b(), load, followed)))
}

/// Whether a move's `source` may hold what a load gives: loads alone define it, or the loop
/// defines it not at all, so it holds its entry value (`let p = head; while (p) p = p.next`).
fn moved_from_load(instructions: &[WideInstruction], source: Register, load: fn(WideInstruction) -> bool, followed: &mut Vec<Register>) -> bool {
    !instructions.iter().any(|candidate| candidate.defined_register() == Some(source)) || loads_define(instructions, source, load, followed)
}

fn field_reads_alone_define(instructions: &[WideInstruction], register: Register) -> bool {
    loads_alone_define(instructions, register, is_field_read)
}

/// A named field read (`GetField`).
fn is_field_read(instruction: WideInstruction) -> bool {
    quench_runtime::staged::reads_named_field(instruction.op())
}

/// An element read (`GetIndex`).
// merge: HEAD also matched `ElementReadOperand`; theirs' staged query covers `GetIndex` only.
fn is_element_read(instruction: WideInstruction) -> bool {
    quench_runtime::staged::reads_element(instruction.op())
}

/// A field read or an element read: the loads whose result a field read may take as its receiver.
fn is_receiver_load(instruction: WideInstruction) -> bool {
    is_field_read(instruction) || is_element_read(instruction)
}

/// Traces a tagged-register rejection at `offset` (`QUENCH_TRACE=osr-reject`).
fn trace_tagged_reject(header: u32, offset: usize, result: Register, reason: &str) {
    if quench_runtime::trace::Channel::OsrReject.on() {
        eprintln!("QUENCH_JS_JIT_OSR_TAGGED_REJECT header={header} offset={offset} reason={reason} result={result}");
    }
}

/// Registers whose bytecode definitions must stay tagged because a nullish comparison
/// branch observes them. Propagate that fact along moves and through constants; other
/// definitions need a general value denotation before they can be admitted.
fn tagged_registers_with_failure(
    instructions: &[WideInstruction],
    constants: &[Value],
    held: &std::collections::BTreeSet<Register>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
    header: u32,
) -> Result<std::collections::BTreeSet<Register>, usize> {
    let numeric_uses: std::collections::BTreeSet<Register> = instructions
        .iter()
        .copied()
        .filter(|instruction| !is_move_row(*instruction))
        .flat_map(number_reads)
        .collect();
    let mut tagged: std::collections::BTreeSet<Register> = tag_sources(instructions, constants, dynamic_arrays, &numeric_uses)
        .chain(held.iter().copied())
        .chain(callee_and_receiver_tags(instructions))
        .chain(store_tags(instructions))
        .collect();
    propagate_tagged(instructions, constants, header, &mut tagged)?;
    Ok(tagged)
}

/// The registers an instruction of the region tags by its own result or its operands: identity tests, the results of
/// tagged-typed instructions, array reads, call windows, strict tests, and the non-Number constants a load defines.
fn tag_sources<'a>(
    instructions: &'a [WideInstruction],
    constants: &'a [Value],
    dynamic_arrays: &'a std::collections::BTreeSet<Register>,
    numeric_uses: &'a std::collections::BTreeSet<Register>,
) -> impl Iterator<Item = Register> + 'a {
    instructions
        .iter()
        .filter_map(|instruction| identity_branch(*instruction, constants).map(|branch| branch.register))
        .chain(
            instructions
                .iter()
                .filter(|instruction| reads_type(**instruction) || instruction.op().allocates()
                    || number_comparison(**instruction).is_some())
                .map(|instruction| instruction.result_register()),
        )
        // An entry array's register; a dynamic array's (one the region defines) is tagged by
        // its values' webs instead (`representations`), as its register may hold Numbers too.
        .chain(instructions.iter().filter_map(|instruction| array_read(*instruction))
            .filter(|register| !dynamic_arrays.contains(register)))
        .chain(instructions.iter().enumerate().flat_map(|(offset, instruction)| call_window_tagged(instructions, numeric_uses, offset, instruction)))
        // The register a strict test against a non-Number constant compares is tagged: its value may be a string.
        .chain(instructions.iter().filter_map(|instruction| strict_constant_test(*instruction, constants).map(|(register, _)| register)))
        .chain(instructions.iter().filter_map(|instruction| {
            if !quench_runtime::staged::loads_constant(instruction.op()) {
                return None;
            }
            let (destination, index) = (instruction.result_register(), instruction.constant_index());
            constants
                .get(index)?
                .as_number()
                .is_none()
                .then_some(destination)
        }))
}

/// The registers a region's objects and callees hold: a call's callee that only field or element reads define, a field
/// receiver the region's field or element reads give (or one it never writes), and a truthiness test of a value only field
/// reads give (a field may hold an object).
fn callee_and_receiver_tags(instructions: &[WideInstruction]) -> impl Iterator<Item = Register> + '_ {
    // A call's callee that only field or element reads define holds a function (a native one the
    // region calls in place); a register the loop also computes numbers into stays untagged.
    instructions.iter().filter(|instruction| quench_runtime::staged::calls_ordinary(instruction.op())).map(|instruction| instruction.register_b())
        .filter(move |callee| loads_alone_define(instructions, *callee, is_receiver_load))
        // A field receiver the region's field or element reads give, or one it never writes (its entry value), holds an object.
        .chain(instructions.iter().filter(|instruction| quench_runtime::staged::reads_named_field(instruction.op())).filter_map(move |instruction| {
            let receiver = object_reads(*instruction)?;
            (loads_alone_define(instructions, receiver, is_receiver_load) || !instructions.iter().any(|candidate| candidate.defined_register() == Some(receiver)))
                .then_some(receiver)
        }))
        // A branch on a value only field reads give tests its truthiness tagged:
        // a field may hold an object.
        .chain(instructions.iter().filter(|instruction| is_truthiness_row(**instruction)).filter_map(move |instruction| {
            let value = instruction.register_a();
            field_reads_alone_define(instructions, value).then_some(value)
        }))
}

/// The registers a region's stores tag: a store whose receiver the region redefines passes its receiver, and a store of a value
/// only field reads give (which may be an object) is tagged as the VM's cached store takes it.
fn store_tags(instructions: &[WideInstruction]) -> impl Iterator<Item = Register> + '_ {
    // A store whose receiver the region redefines passes its receiver, and a value only
    // field reads give (which may be an object), tagged to the VM's cached store
    // (`LoopRegion::dynamic_field_stores`); a Number result is boxed at the store.
    instructions.iter().filter_map(|instruction| instruction.field_store_register().filter(|&receiver|
            instructions.iter().any(|candidate| candidate.defined_register() == Some(receiver))))
        // Any store of a value only field reads give stores it tagged: it may be an object,
        // which the entry's barrier on the receiver covers (`loop_entry_in_lane`).
        .chain(instructions.iter().filter(|instruction| admitted_store(**instruction)).filter_map(move |instruction| {
            let value = instruction.register_a();
            field_reads_alone_define(instructions, value).then_some(value)
        }))
}

/// Extends `tagged` along moves and type tests to the fixed point where every number definition
/// of a tagged register is one that may carry a boxed value; the offset of one that cannot.
fn propagate_tagged(instructions: &[WideInstruction], constants: &[Value], header: u32, tagged: &mut std::collections::BTreeSet<Register>) -> Result<(), usize> {
    let boxed = boxed(instructions);
    loop {
        let before = tagged.len();
        for (offset, instruction) in instructions.iter().copied().enumerate().rev() {
            tag_definition(instruction, offset, (constants, header, &boxed), tagged)?;
        }
        if tagged.len() == before {
            return Ok(());
        }
    }
}

/// What one number definition adds to `tagged`, or the offset where it cannot be admitted.
fn tag_definition(instruction: WideInstruction, offset: usize, (constants, header, boxed): (&[Value], u32, &std::collections::BTreeSet<Register>), tagged: &mut std::collections::BTreeSet<Register>) -> Result<(), usize> {
    let Some(result) = number_definition(instruction) else {
        return Ok(());
    };
    if is_move_row(instruction) {
        let source = instruction.register_b();
        if tagged.contains(&result) || tagged.contains(&source) {
            tagged.insert(result);
            tagged.insert(source);
        }
        return Ok(());
    }
    // A register an allocation also defines is held boxed throughout (`boxed`).
    if !tagged.contains(&result) || boxed.contains(&result) {
        return Ok(());
    }
    match tagged_operand(instruction, constants) {
        Ok(operand) => tagged.extend(operand),
        Err(reason) => {
            trace_tagged_reject(header, offset, result, &reason);
            return Err(offset);
        }
    }
    Ok(())
}

/// The register a tagged number definition `instruction` tags in turn (a type test's operand), or the
/// reason it cannot be admitted: only a definition that may carry a boxed value can be tagged.
fn tagged_operand(instruction: WideInstruction, constants: &[Value]) -> Result<Option<Register>, String> {
    let op = instruction.op();
    if quench_runtime::staged::loads_constant(op) {
        return constants.get(instruction.constant_index()).map(|_| None).ok_or_else(|| "missing_constant".to_owned());
    }
    if carries_boxed(instruction) {
        return Ok(None);
    }
    // A type test reads its operand's tag, and the VM's cell of a heap value
    // (the type-name index exits for one instead).
    if quench_runtime::staged::computes_unary(op) && reads_type(instruction) {
        return Ok(Some(instruction.register_b()));
    }
    Err(format!("unsupported_tagged_definition op={op:?}"))
}

/// Whether `instruction` defines a register that may carry an arbitrary boxed value: an entry
/// capture, a cached field, a global binding, an element, a fresh allocation or a comparison.
fn carries_boxed(instruction: WideInstruction) -> bool {
    let op = instruction.op();
    op.boxes_result() || op.allocates() || (quench_runtime::staged::computes_binary(op) && number_comparison(instruction).is_some())
}

/// The registers of an ordinary call at `offset` that stay boxed: its callee and the arguments
/// moved into its window from registers no number use reads. A call whose callee a field read
/// defined stays under the existing inliner's representation and ownership rules; dynamic and
/// direct calls leave at this exact PC, so their input window must remain boxed through
/// preceding Moves.
fn call_window_tagged(instructions: &[WideInstruction], numeric_uses: &std::collections::BTreeSet<Register>, offset: usize, instruction: &WideInstruction) -> Vec<Register> {
    if !quench_runtime::staged::calls_ordinary(instruction.op()) || callee_read_by_field(instructions, offset, instruction) {
        return Vec::new();
    }
    let base = ImmediateLayout::call_window_base(instruction.imm());
    let count = if quench_runtime::staged::calls_array(instruction.op()) {
        1
    } else {
        usize::from(ImmediateLayout::argument_count(instruction.imm()))
    };
    let mut registers = vec![instruction.register_b()];
    registers.extend((0..count)
        .filter_map(|offset| usize::from(base).checked_add(offset).and_then(|register| u16::try_from(register).ok()))
        .filter(|argument| moved_without_numeric_use(instructions, numeric_uses, offset, *argument)));
    registers
}

/// Whether the call at `offset` reads its callee from a register a field read defined.
fn callee_read_by_field(instructions: &[WideInstruction], offset: usize, call: &WideInstruction) -> bool {
    instructions[..offset]
        .iter()
        .rev()
        .find(|candidate| candidate.defined_register() == Some(call.register_b()))
        .is_some_and(|definition| quench_runtime::staged::reads_named_field(definition.op()))
}

/// Whether `argument` of the call at `offset` is the end of a chain of moves none of whose registers a
/// number use reads, or an alias of one a number use reads.
fn moved_without_numeric_use(instructions: &[WideInstruction], numeric_uses: &std::collections::BTreeSet<Register>, offset: usize, argument: Register) -> bool {
    let mut value = argument;
    let mut moved_argument = false;
    let mut moved_chain = std::collections::BTreeSet::new();
    loop {
        if !moved_chain.insert(value) {
            break;
        }
        if numeric_uses.contains(&value) {
            return false;
        }
        let numeric_move_alias = instructions.iter().any(|candidate| {
            is_move_row(*candidate)
                && candidate.register_b() == value
                && numeric_uses.contains(&candidate.result_register())
        });
        if numeric_move_alias {
            return false;
        }
        let Some(definition) = instructions[..offset]
            .iter()
            .rev()
            .find(|candidate| candidate.defined_register() == Some(value))
        else {
            break;
        };
        if !is_move_row(*definition) {
            break;
        }
        moved_argument = true;
        value = definition.register_b();
    }
    moved_argument
}

pub(crate) use quench_runtime::vm::engine_types::InlineGuard;

/// Where an inlined call's callee is read from: a cached field path, a depth-zero capture, or
/// a caller register the loop never writes (`inline_region`).
#[derive(Clone, Copy, Debug)]
pub(crate) enum CalleeSource {
    Path,
    Capture(u16),
    Register(Register),
}

pub(crate) use quench_runtime::vm::engine_types::InlineFrame;

pub(crate) use quench_runtime::vm::engine_types::MAX_INLINE_PARAMS;

pub(crate) use quench_runtime::vm::engine_types::Origin;

pub(crate) use quench_runtime::vm::engine_types::Inlining;

#[quench_macros::ext(InliningOps1)]
impl Inlining {
    /// The registers past the caller's that the inlined frames occupy: the scratch window a leave
    /// inside one writes and reads (`LoopEntry::scratch_address`, `LoopEntry::scratch_value`).
    pub(crate) fn window(&self) -> usize {
        super::frames_window(self.frames.iter().map(|frame| (frame.base, frame.registers)), self.caller_registers)
    }
}

/// The capture slot bit an inlined callee's capture read carries (`Inlining::callee_captures`):
/// no function's own depth-0 slot reaches it, which `inline_region` checks.
pub(crate) const CALLEE_CAPTURE: u16 = 1 << 15;
/// The capture slot that carries the activation's `this` into a region whose field reads of
/// `this` read its current slots; no function's slot reaches it.
pub(crate) const THIS_CAPTURE: u16 = CALLEE_CAPTURE - 1;

/// What `inline_region` needs of a call's callee.
pub(crate) struct InlineCallee<'a> {
    pub(crate) callee: Value,
    pub(crate) function: u32,
    pub(crate) params: u16,
    pub(crate) registers: u16,
    pub(crate) instructions: Vec<WideInstruction>,
    pub(crate) live: &'a quench_runtime::compile::liveness::RegisterMasks,
}

/// A field read whose value the bytecode's rewrite also stores into a `this` field (the
/// `GetSetThis` fusion: `writes_current_this` with a site's sink), as the instructions it
/// fused: the read of the site's path into the result register, then the `SetThisField`.
/// `None` for any other instruction.
fn inlined_set_this(instruction: WideInstruction, sites: &[FieldSite]) -> Option<Vec<WideInstruction>> {
    (quench_runtime::staged::reads_named_field(instruction.op()) && instruction.result_flags() == quench_runtime::bytecode::SET_THIS_REGISTER)
        .then_some(())?;
    // A site's base names a register of the callee in the site table, which renaming does not
    // reach: the read runs as one named read per step from the renamed base.
    let FieldLookup::Site(index) = instruction.field_lookup()? else { return None };
    let site = *sites.get(index)?;
    let result = instruction.result_register();
    let mut parts = vec![super::meaning_compiled::field_read_record(result, site.base.0, site.first.1, site.first.0)];
    if let Some((atom, cache_site)) = site.second {
        parts.push(super::meaning_compiled::field_read_record(result, FieldBase::register(result).0, cache_site, atom));
    }
    let (sink_atom, sink_site) = site.sink?;
    parts.push(super::meaning_compiled::this_field_store_record(result, 0, sink_site, sink_atom));
    Some(parts)
}

pub(crate) use quench_runtime::bytecode::unfold::{renamed, returns_result as inlined_returning};

/// The ops an inlined callee's instructions may be: those `admit` lowers, its `Return`, and
/// none that names its function's own state (captures, frame, calls).
fn inlinable(op: Op) -> bool {
    op.traits().has(quench_runtime::bytecode::Traits::INLINABLE)
}



/// The registers an instruction reads as objects: a field read's receiver, an indexed
/// access's array.
fn object_reads(instruction: WideInstruction) -> Option<Register> {
    match instruction.op() {
        opcode if quench_runtime::staged::reads_named_field(opcode) => match instruction.field_lookup()? {
            FieldLookup::Atom { base, .. } => base.register_index(),
            _ => None,
        },
        _ if let Some(array) = array_read(instruction) => Some(array),
        _ => instruction.field_store_register(),
    }
}

/// The register an indexed access, or the coercibility check before one, reads as its array.
fn array_read(instruction: WideInstruction) -> Option<Register> {
    match instruction.op() {
        opcode if quench_runtime::staged::reads_element(opcode) => instruction.operand_b().register_index(),
        opcode if quench_runtime::staged::indexes_receiver(opcode) => Some(instruction.register_b()),
        _ => None,
    }
}

/// Whether `instruction` names `register` (a read or a write); an instruction `renamed`
/// cannot rename names every register.
fn mentions(instruction: WideInstruction, register: Register, sites: &[FieldSite]) -> bool {
    // Only a GetField carries a field lookup immediate, so the op is checked first.
    if quench_runtime::staged::reads_named_field(instruction.op()) && matches!(instruction.field_lookup(), Some(FieldLookup::Site(_))) {
        return instruction.result_register() == register
            || field_base(instruction, sites).is_none_or(|base| base.register_index() == Some(register));
    }
    let named = std::cell::Cell::new(false);
    let rename = |name: Register| {
        named.set(named.get() || name == register);
        name
    };
    renamed(instruction, &rename, register, &|target| Some(target)).is_none() || named.get()
}

/// The registers of an inlining region that hold objects: each call's receiver and, where its callee's read is
/// checked, the callee's register, which holds the function its read gives.
fn object_registers(calls: &inlining::PcMap<inlining::Site<'_>>, checked_reads: &inlining::PcMap<u32>, caller: &[WideInstruction], header: u32) -> std::collections::BTreeSet<Register> {
    calls
        .iter()
        .flat_map(|(pc, site)| {
            let callee = checked_reads.contains(pc).then(|| caller[(pc - header) as usize].register_b());
            std::iter::once(site.frame.receiver).chain(callee)
        })
        .collect()
}

/// Whether the setup `run` before the call at `pc` can resume at `resume`: it only computes, no jump
/// lands inside it, and it defines no register live at the resume.
fn setup_resumes(run: &[WideInstruction], (resume, pc): (u32, u32), at_resume: RegisterSet, targets: &std::collections::BTreeSet<u32>) -> bool {
    run.iter().all(|instruction| pure_setup(instruction.op()))
        && (resume + 1..=pc).all(|pc| !targets.contains(&pc))
        && run.iter().all(|instruction| {
            instruction
                .defined_register()
                .is_none_or(|register| !quench_runtime::compile::liveness::register_in(at_resume, usize::from(register)))
        })
}

/// The ops a call's argument setup may run between reading its callee and the call: none
/// has an effect a second run could repeat, so leaving among them resumes at the read.
fn pure_setup(op: Op) -> bool {
    op.traits().has(quench_runtime::bytecode::Traits::PURE_SETUP)
}


/// The region of the loop from `header` to `backedge` with each `Call` in it inlined: the
/// call's callee (`resolve` of the cached field it is read from) runs in place, its registers
/// above the caller's, when it is a function of plain instructions whose every parameter is
/// a Number argument or an object a caller register holds unchanged, and the whole region
/// then is one the tier lowers.
///
/// The call's setup, from its callee's read to the call, is a straight run of `pure_setup`
/// instructions writing no register live at the read: leaving there resumes at the read,
/// which reruns them. The read itself and the moves of the object arguments drop out, so the
/// registers they write, which the setup's function may reuse otherwise, hold nothing for
/// the region. Leaving at a callee's instruction makes the callee's activation
/// (`LaneExit::Inlined`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn inline_region<'a>(
    function: &Function,
    decoded: &[WideInstruction],
    constants: &[Value],
    sites: &[FieldSite],
    live: &quench_runtime::compile::liveness::RegisterMasks,
    header: u32,
    backedge: u32,
    resolve: &mut dyn FnMut(&[FieldUse], CalleeSource) -> Option<InlineCallee<'a>>,
) -> Option<LoopRegion> {
    let (start, end) = (header as usize, backedge as usize);
    (start <= end && end < decoded.len()).then_some(())?;
    let caller = &decoded[start..=end];
    let defines = |register: Register| caller.iter().any(|instruction| instruction.defined_register() == Some(register));
    let targets: std::collections::BTreeSet<u32> = caller
        .iter()
        .filter(|instruction| instruction.op().immediate_role() == ImmediateRole::JumpTarget)
        .map(|instruction| instruction.imm())
        .collect();
    let mask = |pc: u32| live.get(pc as usize);
    let caller_registers = function.registers;
    let mut total = u32::from(caller_registers);
    let mut calls: inlining::PcMap<inlining::Site<'a>> = inlining::PcMap::new(header, caller.len());
    // The caller PCs whose instructions drop out, the setup PCs by the PC they resume at, and
    // the caller instructions the region runs rewritten.
    let mut dropped = inlining::PcMap::new(header, caller.len());
    let mut setup = inlining::PcMap::new(header, caller.len());
    let mut rewritten = inlining::PcMap::new(header, caller.len());
    let caller_stored = inlining::stored_names(caller, sites);
    let mut checked_reads = inlining::PcMap::new(header, caller.len());
    let captured = receivers::captured(caller, mask(header)?);
    for (offset, instruction) in caller.iter().copied().enumerate() {
        if !quench_runtime::staged::calls(instruction.op()) {
            continue;
        }
        let pc = header + offset as u32;
        (instruction.result_flags() == 0 && !instruction.direct_eval() && !instruction.parameter_eval()).then_some(())?;
        let argc = ImmediateLayout::argument_count(instruction.imm());
        let window = ImmediateLayout::call_window_base(instruction.imm());
        let (function_register, mut receiver) = (instruction.register_b(), instruction.register_c());
        if !defines(function_register) {
            // A callee the loop never writes: the closure the register holds at entry, which the VM
            // checks at every native entry. Leaving in the call's setup, the straight run of pure
            // moves before it, resumes at the run's first instruction.
            (function_register < caller_registers
                && quench_runtime::compile::liveness::register_in(mask(header)?, usize::from(function_register))).then_some(())?;
            let start = (0..offset).rev().take_while(|index| pure_setup(caller[*index].op())).last().unwrap_or(offset);
            let resume = header + start as u32;
            let run = &caller[start..offset];
            setup_resumes(run, (resume, pc), mask(resume)?, &targets).then_some(())?;
            let (callee, reached) = inlining::admitted_callee(resolve, None, CalleeSource::Register(function_register), argc, sites)?;
            let bound = inlining::bound_parameters(run, resume, window, &callee, &reached, &defines, &mut dropped)?;
            for setup_pc in resume..pc {
                setup.insert(setup_pc, resume);
            }
            let base = Register::try_from(total).ok()?;
            total += u32::from(callee.registers);
            (total <= RegisterSet::BITS).then_some(())?;
            calls.insert(pc, inlining::Site {
                frame: InlineFrame {
                    call: pc, callee: callee.callee, function: callee.function, callee_register: function_register,
                    window, arguments: argc, result: instruction.result_register(),
                    guard: InlineGuard::Register(function_register), receiver, base, registers: callee.registers, bound,
                },
                callee_path: None, resume, window, result: instruction.result_register(), reached, callee,
            });
            continue;
        }
        // The callee's read: the last write of its register before the call, in a straight run.
        let read_offset = (0..offset).rev().find(|index| caller[*index].defined_register() == Some(function_register))?;
        let read = header + read_offset as u32;
        let definition = caller[read_offset];
        let capture = (is_load_capture_row(definition)
            && definition.capture_depth() == 0 && definition.result_flags() == 0)
            .then(|| definition.capture_slot());
        let mut callee_path = if capture.is_some() { None } else {
            Some(field_path(definition, sites, &std::collections::BTreeMap::new())?)
        };
        // A receiver the region writes is the call's own: a field read right before the
        // callee's, which reads the callee from it (`this.m.am(…)`), and nothing else
        // reads until the call, nor after it. The region gives that read a register of its
        // own, holding the field's value (`held_registers`), and the setup resumes at it.
        let mut resume_offset = read_offset;
        let checked = defines(receiver) && receivers::stored(caller, read_offset, receiver, sites, &|atom| caller_stored.contains(atom as usize));
        if checked {
            checked_reads.insert(pc, read);
            // The callee resolves now through the receiver's own path; native code checks
            // the read each iteration, so the path is never an entry snapshot.
            let own = read_offset - 1;
            let receiver_path = field_path(caller[own], sites, &std::collections::BTreeMap::new())?;
            let callee_path = callee_path.as_mut()?;
            (callee_path.root == FieldReceiver::Register(receiver)).then_some(())?;
            callee_path.root = receiver_path.root;
            callee_path.steps.splice(0..0, receiver_path.steps);
        } else if let Some((root, held)) = receivers::rerooted(caller, read_offset, receiver, &defines, callee_path.as_ref(), &captured) {
            (callee_path.as_mut()?.root, receiver) = (root, held);
        } else if defines(receiver) {
            let callee_path = callee_path.as_mut()?;
            let own = read_offset.checked_sub(1)?;
            let receiver_path = field_path(caller[own], sites, &std::collections::BTreeMap::new())?;
            (caller[own].defined_register() == Some(receiver)
                && receiver_path.root != FieldReceiver::Register(receiver)
                && callee_path.root == FieldReceiver::Register(receiver)
                && callee_path.steps.len() == 1
                && caller[read_offset + 1..offset].iter().all(|instruction| !mentions(*instruction, receiver, sites))
                && !quench_runtime::compile::liveness::register_in(mask(pc + 1)?, usize::from(receiver)))
            .then_some(())?;
            let fresh = Register::try_from(total).ok()?;
            total += 1;
            rewritten.insert(header + own as u32, super::meaning_compiled::field_read_record(fresh, caller[own].b(), caller[own].c(), caller[own].imm()));
            callee_path.root = receiver_path.root;
            callee_path.steps.splice(0..0, receiver_path.steps);
            receiver = fresh;
            resume_offset = own;
        }
        let resume = header + resume_offset as u32;
        let at_resume = mask(resume)?;
        let run = &caller[resume_offset + 1..offset];
        setup_resumes(run, (resume, pc), at_resume, &targets).then_some(())?;
        let source = capture.map_or(CalleeSource::Path, CalleeSource::Capture);
        let (callee, reached) = inlining::admitted_callee(resolve, callee_path.as_ref(), source, argc, sites)?;
        let first = read + 1;
        let bound = inlining::bound_parameters(&caller[read_offset + 1..offset], first, window, &callee, &reached, &defines, &mut dropped)?;
        if !checked {
            dropped.insert(read, ());
        }
        for setup_pc in resume..pc {
            setup.insert(setup_pc, resume);
        }
        let base = Register::try_from(total).ok()?;
        total += u32::from(callee.registers);
        (total <= RegisterSet::BITS).then_some(())?;
        calls.insert(
            pc,
            inlining::Site {
                frame: InlineFrame {
                    call: pc,
                    callee: callee.callee,
                    function: callee.function,
                    callee_register: function_register,
                    window,
                    arguments: argc,
                    result: instruction.result_register(),
                    guard: capture.map_or(InlineGuard::Field(usize::MAX), InlineGuard::Capture),
                    receiver,
                    base,
                    registers: callee.registers,
                    bound,
                },
                callee_path: callee_path.clone(),
                resume,
                window,
                result: instruction.result_register(),
                reached,
                callee,
            },
        );
    }
    (!calls.is_empty()).then_some(())?;
    let layout = inlining::layout(caller, header, &dropped, &calls, sites);
    (layout.length as usize <= MAX_REGION_INSTRUCTIONS).then_some(())?;
    let mut emission = inlining::Emission::new(inlining::Plan {
        header,
        backedge,
        caller,
        sites,
        live,
        calls: &calls,
        dropped: &dropped,
        setup: &setup,
        rewritten: &rewritten,
        layout: &layout,
    });
    emission.run()?;
    let inlining::Emission { instructions, origins, masks, callee_captures, .. } = emission;
    let receivers = object_registers(&calls, &checked_reads, caller, header);
    let header_live = masks.first().copied();
    let mut region = admit_region(
        instructions,
        total as usize,
        constants,
        sites,
        Some(std::rc::Rc::new(quench_runtime::compile::liveness::RegisterMasks::new(masks))),
        header_live,
        header,
        &receivers, MethodCalls::Inliner, &|_| false,
    )
    .ok()?;
    // Dynamic receiver reads use the loop's caller registers and exact caller PCs. Keep
    // inlined regions on the established entry-snapshot contract until their multi-frame
    // recovery maps can represent per-iteration cache misses.
    if !region.dynamic_field_reads.is_empty() {
        return None;
    }
    // Each callee's field, which the entry reads and guards still holds it, read through
    // the region's held registers.
    let held: std::collections::BTreeMap<Register, FieldPath> =
        region.held.iter().map(|(register, (path, _))| (*register, path.clone())).chain(captured).collect();
    let frames = inlining::guarded_frames(calls, &checked_reads, &|register| held.get(&register), caller_registers, &defines, &mut region)?;
    region.inlining = Some(Box::new(Inlining { origins, frames, callee_captures, caller_registers, latch: backedge }));
    Some(region)
}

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
        let index = if self.inlining.is_some() { (pc - self.header) as usize } else { pc as usize };
        live.is_live(index, register)
    }

    /// The byte offset in the entry record of the element pointer, length and capacity of the array
    /// `register` holds throughout the region, when the entry pushes one for it.
    pub(crate) fn array_entry_offset(&self, register: Register) -> Option<u64> {
        let k = self.arrays.iter().position(|array| array.register == register)?;
        Some(((field_word(self, self.fields.len()) + k * ARRAY_WORDS) * std::mem::size_of::<u64>()) as u64)
    }

    /// The field whose value `register` holds at every read, when it is one the region
    /// writes only with that field's reads (`held_registers`).
    pub(crate) fn held_field(&self, register: Register) -> Option<usize> {
        self.held.get(&register).map(|(_, index)| *index)
    }
}

/// The entry record native code reads: each capture's value, then each cached field's,
/// then each array's element pointer, length and capacity, then each guarded field-store
/// pointer. Only the words pushed are ever read, by native code and by `captures` and
/// `field_value`, so the rest stay uninitialized.
pub(crate) struct LoopEntry {
    words: [std::mem::MaybeUninit<u64>; ENTRY_WORDS],
    length: usize,
    /// An inlining region's callee registers, which leaving at an inlined instruction
    /// writes back here for its activation.
    scratch: [std::mem::MaybeUninit<u64>; MAX_REGION_REGISTERS],
    /// What the budget word was primed with for the current run (`set_backedge_budget`; `BACKEDGE_BUDGET` by default).
    primed: i64,
}

/// The longest array a region indexes: a negative `i32` index zero-extends past it, so one
/// unsigned comparison bounds every `i32` index.
pub(crate) const MAX_INDEXED_LENGTH: usize = i32::MAX as usize;
/// The first record word counts executions of the region's own backward edge: the iterations
/// a run completed natively, which weigh what its entry paid for (`LoopSite::note_run`).
const ENTRY_BACKEDGE_COUNT: usize = 0;
/// The backward edges one native run may take before it leaves to the interpreter, which re-enters the loop (a run's
/// budget is the record's first word, primed here and debited by the stencils' `count_edge` and the lane's flush).
pub(crate) const BACKEDGE_BUDGET: i64 = 1 << 20;
pub(crate) const ENTRY_CAPTURES: usize = 1;

/// The entry word of the region's `index`th field: the single home of the record's field
/// layout, shared by the verified lowering and the lane region's snapshot reads.
pub(crate) fn field_word(region: &LoopRegion, index: usize) -> usize {
    ENTRY_CAPTURES + region.captures.len() + index
}
/// An array's entry words: its element pointer, its length, then its capacity (which only
/// a written array's appends read).
pub(crate) const ARRAY_WORDS: usize = 3;
const FIELD_STORE_WORDS: usize = 1;
/// The heap views native reads use (`LoopEntry::push_native_heap`): the object records'
/// base, the property values' base and count, and the array records' base.
const NATIVE_HEAP_WORDS: usize = 4;
const ENTRY_WORDS: usize =
    ENTRY_CAPTURES
        + MAX_REGION_CAPTURES
        + ARRAY_WORDS * MAX_REGION_ARRAYS
        + MAX_REGION_FIELDS
        + FIELD_STORE_WORDS * MAX_REGION_FIELD_STORES
        + NATIVE_HEAP_WORDS;

impl LoopEntry {
    pub(crate) fn new() -> Self {
        let mut words = [std::mem::MaybeUninit::uninit(); ENTRY_WORDS];
        // The backward-edge budget is the one leading word native code reads before any push.
        words[ENTRY_BACKEDGE_COUNT].write(BACKEDGE_BUDGET as u64);
        Self { words, length: ENTRY_CAPTURES, scratch: [std::mem::MaybeUninit::uninit(); MAX_REGION_REGISTERS], primed: BACKEDGE_BUDGET }
    }

    /// Number of taken executions of this region's backward edge in the most recent run: the budget the word was
    /// primed with less what it has left.
    pub(crate) fn backedge_count(&self) -> u64 {
        // SAFETY: `new` initializes the budget word.
        let left = unsafe { self.words[ENTRY_BACKEDGE_COUNT].assume_init() } as i64;
        (self.primed - left).max(0) as u64
    }

    /// Lets a b-jit region's run take at most `budget` backward edges (`LoopTier::backedge_budget`): the word is
    /// primed with it, and the stencil edge that debits it to zero leaves at the jump, so a loop due to move to u-jit
    /// leaves its stencil code mid-run. Never above `BACKEDGE_BUDGET`, the run's own bound.
    pub(crate) fn set_backedge_budget(&mut self, budget: u64) {
        self.primed = i64::try_from(budget).unwrap_or(BACKEDGE_BUDGET).clamp(1, BACKEDGE_BUDGET);
        self.words[ENTRY_BACKEDGE_COUNT].write(self.primed as u64);
    }

    /// The record's words. Native OSR may also update the private first counter word.
    pub(crate) fn words_mut(&mut self) -> *mut u64 {
        debug_assert!(self.length <= ENTRY_WORDS);
        self.words.as_mut_ptr().cast()
    }

    fn push(&mut self, word: u64) {
        self.words[self.length].write(word);
        self.length += 1;
    }

    /// Captures come first, in the region's order.
    pub(crate) fn push_capture(&mut self, value: Value) {
        self.push(value.to_bits());
    }

    /// The first `count` capture values, as pushed.
    pub(crate) fn captures(&self, count: usize) -> impl Iterator<Item = Value> + '_ {
        debug_assert!(ENTRY_CAPTURES + count <= self.length);
        self.words[ENTRY_CAPTURES..ENTRY_CAPTURES + count]
            .iter()
            // SAFETY: the first `count` words after the leading ones are the pushed captures.
            .map(|word| Value::from_bits(unsafe { word.assume_init() }))
    }

    /// Arrays follow the fields, in the region's order. An array longer than
    /// `MAX_INDEXED_LENGTH` declines the entry.
    pub(crate) fn push_array<T>(&mut self, elements: *mut T, length: usize, capacity: usize) -> Option<()> {
        (length <= MAX_INDEXED_LENGTH).then_some(())?;
        let end = self.length + ARRAY_WORDS;
        self.words[self.length..end].copy_from_slice(&[
            std::mem::MaybeUninit::new(elements.addr() as u64),
            std::mem::MaybeUninit::new(length as u64),
            std::mem::MaybeUninit::new(capacity.min(MAX_INDEXED_LENGTH) as u64),
        ]);
        self.length = end;
        Some(())
    }


    /// A warmed own-data field slot guarded by the VM during entry setup.
    pub(crate) fn push_field_store(&mut self, slot: *mut Value) {
        self.push(slot.addr() as u64);
    }

    /// Heap views for native field reads and array accesses (`NATIVE_HEAP_WORDS`). The
    /// pointers are valid only for this synchronous run and are never retained in compiled
    /// code.
    pub(crate) fn push_native_heap(
        &mut self,
        objects: *const quench_runtime::tier_surface::Object,
        properties: *const Value,
        property_len: usize,
        arrays: *const quench_runtime::tier_surface::ArrayObject,
    ) {
        self.push(objects.addr() as u64);
        self.push(properties.addr() as u64);
        self.push(property_len as u64);
        self.push(arrays.addr() as u64);
    }

    /// The value of the region's `index`th field as pushed: its word follows the captures
    /// and the fields before it.
    pub(crate) fn field_value(&self, region: &LoopRegion, index: usize) -> Value {
        let word = field_word(region, index);
        debug_assert!(word < self.length);
        // SAFETY: the caller pushed the field, after the captures and the fields before it.
        Value::from_bits(unsafe { self.words[word].assume_init() })
    }

    /// The scratch window an inlining region's leave inside an inlined callee writes the
    /// callee's live registers to, at each register's offset past the caller's
    /// (`JsStepDispatch::inlined`).
    /// The window's first `width` words start `undefined`, so a register the leave did not write
    /// reads as a value even if the callee's and the unit's liveness ever disagreed; only inlining
    /// regions ask for the window, and `scratch_value` reads no word past `Inlining::window`.
    pub(crate) fn scratch_address(&mut self, width: usize) -> usize {
        let filled = width.min(self.scratch.len());
        self.scratch[..filled].fill(std::mem::MaybeUninit::new(Value::UNDEFINED.to_bits()));
        self.scratch.as_mut_ptr().addr()
    }

    /// The value an inlined callee's register `register` of an inlining region took when
    /// native code left at an inlined instruction: `undefined` where it was not live.
    ///
    /// # Safety
    /// The exit wrote the register back: it is live at the callee's PC the exit names.
    pub(crate) unsafe fn scratch_value(&self, inlining: &Inlining, register: Register) -> Value {
        // SAFETY: as the caller promises.
        Value::from_bits(unsafe { self.scratch[usize::from(register - inlining.caller_registers)].assume_init() })
    }

    /// A field's value; a Number field's must be a Number.
    pub(crate) fn push_field(&mut self, value: Value, tagged: bool) -> Option<()> {
        (tagged || value.as_number().is_some()).then_some(())?;
        self.push(value.to_bits());
        Some(())
    }
}

/// The arithmetic and comparison a region lowers, by the operator's tag.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Arithmetic {
    Float(NumberArithmetic),
    Int32(quench_runtime::vm::operations::NumberBitwise),
    Remainder,
}

fn arithmetic(instruction: WideInstruction, operator: u32) -> Option<Arithmetic> {
    if quench_runtime::staged::computes_binary(instruction.op()) && operator == quench_runtime::vm::operations::REMAINDER {
        return Some(Arithmetic::Remainder);
    }
    if let Some(operation) = NumberArithmetic::from_js_instruction(instruction.op(), operator) {
        return Some(Arithmetic::Float(operation));
    }
    quench_runtime::vm::operations::NumberBitwise::from_js_instruction(instruction.op(), operator)
        .map(Arithmetic::Int32)
}

/// Fused numeric mask truthiness. Other arithmetic/heap truthiness stays on its
/// existing path; both operands must satisfy the region's Number guards.
fn bitwise_condition(instruction: WideInstruction) -> Option<NumberBitwise> {
    (quench_runtime::staged::compare_jump(instruction.op())).then_some(())?;
    NumberBitwise::from_operator(instruction.binary_operator_field())
        .filter(|operation| *operation == NumberBitwise::And)
}

fn number_comparison(instruction: WideInstruction) -> Option<quench_runtime::vm::operations::NumberRelation> {
    (quench_runtime::staged::computes_binary(instruction.op()))
        .then(|| quench_runtime::vm::operations::NumberRelation::from_operator(instruction.binary_operator()))
        .flatten()
}


/// A unary operator a region lowers on a Number.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Unary {
    Number(NumberUnary),
    BitwiseNot,
}

fn unary(instruction: WideInstruction, operator: u32) -> Option<Unary> {
    if let Some(operation) = NumberUnary::from_js_instruction(instruction.op(), operator) {
        return Some(Unary::Number(operation));
    }
    (quench_runtime::staged::computes_unary(instruction.op()) && operator == UnaryOperator::BitwiseNot as u32)
        .then_some(Unary::BitwiseNot)
}

/// What each register of a region holds: a scalar in a representation, or an indexed array whose
/// elements are held in `elements`, and whether the region stores into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Scalar(Representation),
    Array { elements: Representation, written: bool },
}

impl Role {
    /// The role that holds both `self` and `other`, or `None` when no single role does. Only
    /// Float64 and Tagged elements join; a Tagged scalar widens an array, and an array joins a
    /// Tagged scalar's register as a Tagged array.
    fn join(self, other: Role) -> Option<Role> {
        use Representation::{Float64, Tagged};
        let boxed = |elements: Representation| matches!(elements, Float64 | Tagged);
        match (self, other) {
            (Role::Scalar(Float64), Role::Scalar(Float64)) => Some(self),
            (Role::Scalar(Tagged), Role::Scalar(Tagged)) => Some(self),
            (Role::Array { elements: a, written }, Role::Array { elements: b, written: more })
                if boxed(a) && boxed(b) =>
            {
                Some(Role::Array { elements: a.max(b), written: written || more })
            }
            (Role::Array { elements, written }, Role::Scalar(Tagged)) if boxed(elements) => {
                Some(Role::Array { elements: Tagged, written })
            }
            (Role::Scalar(Tagged), Role::Array { written, .. }) => Some(Role::Array { elements: Tagged, written }),
            _ => None,
        }
    }
}

struct Admission<'a> {
    constants: &'a [Value],
    /// The registers an allocation defines (`boxed`).
    boxed: std::collections::BTreeSet<Register>,
    roles: std::collections::BTreeMap<Register, Role>,
    captures: Vec<u16>,
    pub(crate) fields: Vec<FieldUse>,
    numbers: std::collections::BTreeMap<usize, f64>,
    values: std::collections::BTreeMap<usize, Value>,
    /// The arrays registers hold that hold a field's value (`held_registers`), each with
    /// whether the region stores into it.
    field_arrays: std::collections::BTreeMap<Register, bool>,
}

impl Admission<'_> {
    /// Notes `register` as an indexed array: one a field read defines, else an entry array.
    fn array(&mut self, register: Register, written: bool) -> Option<()> {
        match self.field_arrays.get_mut(&register) {
            Some(stored) => {
                *stored |= written;
                Some(())
            }
            None => self.note(register, Role::Array { elements: Representation::Float64, written }),
        }
    }

    fn note(&mut self, register: Register, role: Role) -> Option<()> {
        let joined = match self.roles.get(&register).copied() {
            None => role,
            Some(old) => old.join(role)?,
        };
        self.roles.insert(register, joined);
        Some(())
    }

    /// A Number a register an allocation also defines holds boxed: the lane gives each of
    /// its values its own representation.
    fn number(&mut self, register: Register) -> Option<()> {
        if self.boxed.contains(&register) { return self.tagged(register); }
        self.note(register, Role::Scalar(Representation::Float64))
    }

    fn tagged(&mut self, register: Register) -> Option<()> {
        self.note(register, Role::Scalar(Representation::Tagged))
    }

    fn any_constant(&mut self, index: usize) -> Option<Value> {
        let value = *self.constants.get(index)?;
        self.values.insert(index, value);
        Some(value)
    }

    fn constant(&mut self, index: usize) -> Option<f64> {
        let number = self.any_constant(index)?.as_number()?;
        self.numbers.insert(index, number);
        Some(number)
    }

    /// Whether the operand names a Number the region reads: a register, noted as one, or a
    /// Number constant.
    fn source(&mut self, operand: Operand) -> Option<()> {
        match operand.kind()? {
            OperandKind::Register => self.number(operand.payload()),
            OperandKind::Constant => self.constant(usize::from(operand.payload())).map(|_| ()),
            OperandKind::Field | OperandKind::Local => None,
        }
    }

    /// The result register of an instruction whose result is only a register write.
    fn result(&mut self, instruction: WideInstruction) -> Option<Register> {
        (instruction.result_flags() == 0).then_some(())?;
        let register = instruction.result_register();
        self.number(register)?;
        Some(register)
    }
}

/// The region of the loop from `header` to its backward jump at `backedge`, when every
/// instruction in it is one the tier lowers.
/// Whether the span `start..=end` of a `len`-instruction function is one a region may take (`MAX_REGION_INSTRUCTIONS`).
fn check_region_span(len: usize, start: usize, end: usize, backedge: u32) -> Result<(), RegionAnalysisFailure> {
    if start > end || end >= len || end - start >= MAX_REGION_INSTRUCTIONS {
        return Err(RegionAnalysisFailure { reason: RegionRejection::RegionTooLarge, pc: backedge });
    }
    Ok(())
}

pub(crate) fn region(
    function: &Function,
    decoded: &[WideInstruction],
    constants: &[Value],
    sites: &[FieldSite],
    live: Option<&std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header: u32,
    backedge: u32,
    method_calls: MethodCalls,
    native_call: &dyn Fn(usize) -> bool,
) -> Result<LoopRegion, RegionAnalysisFailure> {
    let (start, end) = (header as usize, backedge as usize);
    check_region_span(decoded.len(), start, end, backedge)?;
    let header_live = live.and_then(|live| live.get(start));
    let admitted = admit_region(
        decoded[start..=end].to_vec(),
        usize::from(function.registers),
        constants,
        sites,
        live.cloned(),
        header_live,
        header,
        &std::collections::BTreeSet::new(),
        method_calls,
        native_call,
    );
    // The BaseJIT tier proves each operand where its row reads it and needs no roles: its plan
    // lowers every instruction, so a loop the role analysis rejects is still its span wherever
    // b-jit runs: the default mode runs such a loop as b-jit runs it, never in the interpreter.
    match admitted {
        Err(_) if crate::compiled::admission::tier_runs(&[crate::compiled::admission::Tier::Base]) =>
            LoopRegion::span(decoded[start..=end].to_vec(), constants, live, header).ok_or(RegionAnalysisFailure { reason: RegionRejection::RegionTooLarge, pc: backedge }),
        admitted => admitted,
    }
}

/// The region of `instructions`, at PCs from `header`, of a function with `registers`
/// registers whose liveness by PC is `live` (`header_live` at the header); `objects` are
/// registers read as objects beyond those the instructions show, so tagged
/// (`tagged_registers`) and holding a field's value where they can (`held_registers`).
#[allow(clippy::too_many_arguments)]
fn admit_region(
    instructions: Vec<WideInstruction>,
    registers: usize,
    constants: &[Value],
    sites: &[FieldSite],
    live: Option<std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header_live: Option<RegisterSet>,
    header: u32,
    objects: &std::collections::BTreeSet<Register>,
    method_calls: MethodCalls,
    native_call: &dyn Fn(usize) -> bool,
) -> Result<LoopRegion, RegionAnalysisFailure> {
    // A loop whose every iteration leaves (at a call, a throw) is still a region where the stencil tier runs:
    // BaseJIT lowers each instruction (`base_region::steps`), and Cranelift never compiles the loop (`stencil_only`).
    let leaves = (!crate::compiled::admission::stencil_only()).then(|| iteration::iterates_natively(&instructions, header, method_calls, native_call).err()).flatten();
    if let Some(offset) = leaves && !crate::compiled::admission::tier_runs(&[crate::compiled::admission::Tier::Base]) {
        return Err(RegionAnalysisFailure::at(RegionRejection::UnsupportedInstruction(instructions[offset].op() as u16), header, offset));
    }
    let stencil_only = leaves.is_some();
    match admit_register_roles(
        instructions.clone(), registers, constants, sites, live.clone(), header_live, header, objects, method_calls,
    ) {
        Ok(region) => Ok(LoopRegion { stencil_only, ..region }),
        // A loop the register analysis rejects is admitted on value identities where it can be; a
        // call the renamed loop stops at is the inliner's (`is_call_boundary`).
        Err(failure) => match lifetime::admit_lifetime_roles(instructions, registers, constants, sites, live, header, objects, method_calls) {
            Some(Ok(region)) => Ok(LoopRegion { stencil_only, ..region }),
            Some(Err(renamed)) if renamed.is_call_boundary() => Err(renamed),
            _ => Err(failure),
        },
    }
}

/// The region offsets a jump lands on.
fn block_starts(instructions: &[WideInstruction], header: u32) -> std::collections::BTreeSet<usize> {
    instructions.iter()
        .filter(|instruction| instruction.op().control_flow_layout().jumps())
        .map(|instruction| (instruction.jump_target() as usize).wrapping_sub(header as usize)).collect()
}

/// Whether an access of `register` is reached by a definition that makes it no array: `None`
/// where the region defines it nowhere, else the offset of such a definition, if any. Only the
/// definitions that reach an access matter: a register a later statement reuses for a number is
/// no array there. An access reached by a definition earlier in its own straight-line code is
/// reached by that one alone; any other access by every definition.
fn redefinition(instructions: &[WideInstruction], register: Register,
    block_starts: &std::collections::BTreeSet<usize>) -> Option<Option<usize>> {
    let definitions: Vec<usize> = instructions.iter().enumerate()
        .filter(|(_, instruction)| native_definition(**instruction) == Some(register)).map(|(offset, _)| offset).collect();
    if definitions.is_empty() { return None; }
    let accesses = instructions.iter().enumerate()
        .filter(|(_, instruction)| quench_runtime::staged::indexes_receiver(instruction.op()) && object_reads(**instruction) == Some(register))
        .map(|(offset, _)| offset);
    let mut reaching = std::collections::BTreeSet::new();
    for access in accesses {
        let local = (0..access).rev().find(|at| definitions.contains(at) || block_starts.contains(at))
            .filter(|at| definitions.contains(at));
        match local {
            Some(at) => { reaching.insert(at); }
            None => reaching.extend(definitions.iter().copied()),
        }
    }
    Some(reaching.into_iter().find(|offset| {
        let instruction = instructions[*offset];
        !instruction.op().carries_boxed_value()
    }))
}

/// The registers the region indexes that it defines (other than one holding a field's value at
/// every read, `paths`): they hold no entry array, each access reading the array it holds then
/// (`LoopRegion::dynamic_arrays`). Every definition reaching an access reads an element, field,
/// capture or environment local, or moves one, whose value stays tagged; any other but an exit's
/// is refused.
fn dynamic_arrays(instructions: &[WideInstruction], paths: &std::collections::BTreeMap<Register, FieldPath>,
    header: u32) -> Result<std::collections::BTreeSet<Register>, RegionAnalysisFailure> {
    let mut dynamic_arrays = std::collections::BTreeSet::new();
    let block_starts = block_starts(instructions, header);
    for register in instructions
        .iter()
        .filter(|instruction| quench_runtime::staged::indexes_receiver(instruction.op()))
        .filter_map(|instruction| object_reads(*instruction))
        .filter(|register| !paths.contains_key(register))
        .collect::<std::collections::BTreeSet<_>>()
    {
        match redefinition(instructions, register, &block_starts) {
            None => continue,
            Some(Some(offset)) => return Err(RegionAnalysisFailure::at(RegionRejection::ArrayRedefined, header, offset)),
            Some(None) => {}
        }
        dynamic_arrays.insert(register);
    }
    Ok(dynamic_arrays)
}

#[allow(clippy::too_many_arguments)]
fn admit_register_roles(
    instructions: Vec<WideInstruction>,
    registers: usize,
    constants: &[Value],
    sites: &[FieldSite],
    live: Option<std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header_live: Option<RegisterSet>,
    header: u32,
    objects: &std::collections::BTreeSet<Register>,
    method_calls: MethodCalls,
) -> Result<LoopRegion, RegionAnalysisFailure> {
    let backedge = header + instructions.len() as u32 - 1;
    let (rooted, paths) = held_paths(&instructions, sites, header_live, objects);
    let dynamic_arrays = dynamic_arrays(&instructions, &paths, header)?;
    let mut tagged = tagged_or_reject(&instructions, constants, objects, &paths, &dynamic_arrays, header)?;
    tagged.extend(paths.keys().copied());
    // The names the region stores on a receiver it never rewrites (`this`, or an unchanged register): a read of one through
    // that receiver reads its current slot at the read.
    let written: std::collections::BTreeSet<Register> = instructions.iter().filter_map(|instruction| instruction.defined_register()).collect();
    let mut pass = RolesPass::new(&instructions, header, constants, sites, objects, method_calls, &rooted, &paths, &dynamic_arrays, &tagged, &written);
    for (offset, instruction) in instructions.iter().copied().enumerate() {
        pass.scan(offset, instruction)?;
    }
    let RolesPass { mut admission, field_reads, dynamic_field_reads, field_stores, field_store_sites, dynamic_field_stores, stored_fixed, .. } = pass;
    let held = held_fields(&mut admission, paths);
    check_field_stores(&admission, &instructions, &field_stores, &field_store_sites, &stored_fixed, header)?;
    let identity_branches = identity_branch_map(&instructions, constants, header);
    check_field_limits(&admission, &field_store_sites, backedge)?;
    check_read_receivers(&admission, &instructions, &field_reads, &dynamic_field_reads, header)?;
    check_role_limits(&admission, registers, backedge)?;
    let (numbers, tagged_roles) = register_roles(&admission);
    let arrays = array_uses(&admission, &instructions, &dynamic_arrays, &held, backedge)?;
    let (stored_captures, captures) = split_stored_captures(admission.captures, &instructions);
    Ok(LoopRegion {
        stencil_only: false, header, backedge, numbers, tagged: tagged_roles, arrays, captures, stored_captures,
        fields: admission.fields, field_reads, dynamic_field_reads, dynamic_arrays, field_stores, dynamic_field_stores,
        field_store_sites, held, identity_branches, instructions, constants: admission.numbers, live, inlining: None,
    })
}

/// The state of the roles pass over a region's instructions (`admit_register_roles`): the field reads and stores the region
/// makes, and the roles its registers take.
struct RolesPass<'a, 'c> {
    instructions: &'a [WideInstruction],
    header: u32,
    constants: &'c [Value],
    sites: &'a [FieldSite],
    objects: &'a std::collections::BTreeSet<Register>,
    method_calls: MethodCalls,
    rooted: &'a std::collections::BTreeMap<Register, FieldPath>,
    paths: &'a std::collections::BTreeMap<Register, FieldPath>,
    dynamic_arrays: &'a std::collections::BTreeSet<Register>,
    tagged: &'a std::collections::BTreeSet<Register>,
    /// The names the region stores on a receiver it never rewrites (`stored_fixed_names`).
    stored_fixed: std::collections::BTreeSet<(quench_runtime::bytecode::Atom, FieldReceiver)>,
    /// The registers an instruction of the region defines.
    defined_registers: std::collections::BTreeSet<Register>,
    /// Whether the region makes a call the region continues past, which may write any field.
    calls: bool,
    admission: Admission<'c>,
    field_reads: std::collections::BTreeMap<u32, usize>,
    dynamic_field_reads: std::collections::BTreeMap<u32, usize>,
    field_stores: std::collections::BTreeMap<u32, usize>,
    field_store_sites: Vec<FieldStore>,
    dynamic_field_stores: std::collections::BTreeMap<u32, (quench_runtime::bytecode::Atom, u16)>,
}

impl<'a, 'c> RolesPass<'a, 'c> {
    /// The pass over `instructions`, before any of them is scanned.
    fn new(
        instructions: &'a [WideInstruction],
        header: u32,
        constants: &'c [Value],
        sites: &'a [FieldSite],
        objects: &'a std::collections::BTreeSet<Register>,
        method_calls: MethodCalls,
        rooted: &'a std::collections::BTreeMap<Register, FieldPath>,
        paths: &'a std::collections::BTreeMap<Register, FieldPath>,
        dynamic_arrays: &'a std::collections::BTreeSet<Register>,
        tagged: &'a std::collections::BTreeSet<Register>,
        written: &std::collections::BTreeSet<Register>,
    ) -> Self {
        Self {
            instructions,
            header,
            constants,
            sites,
            objects,
            method_calls,
            rooted,
            paths,
            dynamic_arrays,
            tagged,
            stored_fixed: stored_fixed_names(instructions, written),
            defined_registers: written.clone(),
            calls: instructions.iter().any(|instruction| quench_runtime::staged::calls_ordinary(instruction.op())),
            admission: empty_admission(constants, instructions),
            field_reads: std::collections::BTreeMap::new(),
            dynamic_field_reads: std::collections::BTreeMap::new(),
            field_stores: std::collections::BTreeMap::new(),
            field_store_sites: Vec::new(),
            dynamic_field_stores: std::collections::BTreeMap::new(),
        }
    }

    /// Scans the instruction at `offset`: its field read or store, a method call the inliner does not take, and its role.
    fn scan(&mut self, offset: usize, instruction: WideInstruction) -> Result<(), RegionAnalysisFailure> {
        if quench_runtime::staged::reads_named_field(instruction.op()) {
            self.read_field(offset, instruction)?;
        }
        if admitted_store(instruction) {
            self.store_field(offset, instruction)?;
        }
        self.check_method_call(offset, instruction)?;
        if let Some(register) = object_reads(instruction).filter(|register| self.paths.contains_key(register)) {
            self.admission.field_arrays.entry(register).or_insert(false);
        }
        if admit(&mut self.admission, instruction, self.constants, self.tagged, &self.defined_registers, self.dynamic_arrays).is_none() {
            self.trace_reject(offset, instruction);
            return Err(RegionAnalysisFailure::at(
                RegionRejection::UnsupportedInstruction(instruction.op() as u16),
                self.header,
                offset,
            ));
        }
        Ok(())
    }

    /// A named field read: its field use, and whether it reads the receiver's current slot (`dynamic_field_reads`).
    fn read_field(&mut self, offset: usize, instruction: WideInstruction) -> Result<(), RegionAnalysisFailure> {
        let path = field_path(instruction, self.sites, self.rooted).ok_or_else(|| {
            RegionAnalysisFailure::at(
                RegionRejection::UnsupportedInstruction(instruction.op() as u16),
                self.header,
                offset,
            )
        })?;
        let index = intern_field(&mut self.admission.fields, &path, self.tagged.contains(&instruction.result_register()));
        self.field_reads.insert(offset as u32, index);
        if path.steps.len() == 1
            && let FieldReceiver::Register(receiver) = path.root
            && self.defined_registers.contains(&receiver)
            // A field result used as an array base is entry-pinned separately by the
            // array lowering, so leave that combination on the conservative path.
            && !self.feeds_array_base(instruction.result_register())
        {
            self.dynamic_field_reads.insert(offset as u32, index);
        } else if path.steps.len() == 1 && (self.calls || self.stored_fixed.contains(&(path.steps[0].0, path.root))) {
            self.dynamic_field_reads.insert(offset as u32, index);
            if path.root == FieldReceiver::This && !self.admission.captures.contains(&THIS_CAPTURE) {
                self.admission.captures.push(THIS_CAPTURE);
            }
        }
        Ok(())
    }

    /// Whether a register is read as an array base by an instruction of the region.
    fn feeds_array_base(&self, register: Register) -> bool {
        self.instructions.iter().any(|candidate| quench_runtime::staged::indexes_receiver(candidate.op()) && object_reads(*candidate) == Some(register))
    }

    /// A named field store: a store on a receiver the region redefines (`redefined_store`), else on a fixed one (`fixed_store`).
    fn store_field(&mut self, offset: usize, instruction: WideInstruction) -> Result<(), RegionAnalysisFailure> {
        if instruction.result_flags() != 0 || instruction.returns_from_frame() {
            return Err(RegionAnalysisFailure::at(
                RegionRejection::UnsupportedInstruction(instruction.op() as u16),
                self.header,
                offset,
            ));
        }
        let receiver = instruction.field_store_register().map_or(FieldReceiver::This, FieldReceiver::Register);
        let atom = instruction.atom_index();
        let cache_site = instruction.cache_site_index();
        if let FieldReceiver::Register(register) = receiver
            && self.defined_registers.contains(&register)
        {
            self.redefined_store(offset, atom, cache_site)
        } else {
            self.fixed_store(offset, receiver, atom, cache_site)
        }
    }

    /// A store through a receiver the region redefines: it stores through the VM's cached store at the instruction, so every
    /// read of its name must read the current slot too.
    fn redefined_store(&mut self, offset: usize, atom: quench_runtime::bytecode::Atom, cache_site: u16) -> Result<(), RegionAnalysisFailure> {
        let current = |candidate: &WideInstruction| {
            field_path(*candidate, self.sites, self.rooted).is_some_and(|path| {
                path.steps.len() == 1
                    && matches!(path.root, FieldReceiver::Register(register) if self.defined_registers.contains(&register))
            })
        };
        if self.instructions.iter().any(|candidate| reads_name(*candidate, self.sites, atom) && !current(candidate)) {
            return Err(RegionAnalysisFailure::at(RegionRejection::FieldMutation, self.header, offset));
        }
        self.dynamic_field_stores.insert(offset as u32, (atom, cache_site));
        Ok(())
    }

    /// A store through a receiver the region never rewrites: the slot pointer is captured at entry. A read of the name through
    /// that receiver reads the current slot (`stored_fixed`), as does one through another receiver the region stores the name
    /// on, which may be the same object; any other read of it could alias and keep a stale value.
    fn fixed_store(&mut self, offset: usize, receiver: FieldReceiver, atom: quench_runtime::bytecode::Atom, cache_site: u16) -> Result<(), RegionAnalysisFailure> {
        if self.instructions.iter().any(|candidate| {
            reads_name(*candidate, self.sites, atom)
                && !field_path(*candidate, self.sites, self.rooted).is_some_and(|path| path.steps.len() == 1
                    && (path.root == receiver || self.stored_fixed.contains(&(atom, path.root))))
        }) {
            return Err(RegionAnalysisFailure::at(RegionRejection::FieldMutation, self.header, offset));
        }
        let site = FieldStore { receiver, atom, cache_site };
        let index = self.field_store_sites.iter().position(|existing| *existing == site).unwrap_or_else(|| {
            self.field_store_sites.push(site);
            self.field_store_sites.len() - 1
        });
        self.field_stores.insert(offset as u32, index);
        Ok(())
    }

    /// A field-resolved method call is the inliner's (`MethodCalls::inlined`), unless the inliner declined it: a call of a
    /// register defined by a named field read is refused. Dynamic and direct calls have no such owner.
    fn check_method_call(&self, offset: usize, instruction: WideInstruction) -> Result<(), RegionAnalysisFailure> {
        if self.method_calls.inlined(self.objects) && quench_runtime::staged::calls_ordinary(instruction.op()) {
            let callee_register = instruction.register_b();
            if self.instructions[..offset]
                .iter()
                .rev()
                .find(|candidate| candidate.defined_register() == Some(callee_register))
                .is_some_and(|definition| quench_runtime::staged::reads_named_field(definition.op()))
            {
                return Err(RegionAnalysisFailure::at(
                    RegionRejection::UnsupportedInstruction(instruction.op() as u16),
                    self.header,
                    offset,
                ));
            }
        }
        Ok(())
    }

    /// Traces the instruction the roles pass rejects (`QUENCH_JS_JIT_OSR_REJECT`).
    fn trace_reject(&self, offset: usize, instruction: WideInstruction) {
        if quench_runtime::trace::Channel::OsrReject.on() {
            let constant = (quench_runtime::staged::loads_constant(instruction.op()))
                .then(|| self.constants.get(instruction.constant_index()).copied());
            let result = instruction.defined_register();
            eprintln!(
                "QUENCH_JS_JIT_OSR_REJECT header={header} offset={offset} op={:?} a={} b={} c={} imm={} constants_len={} result={result:?} tagged_result={} result_role={:?} constant={:?}",
                instruction.op(),
                instruction.a(),
                instruction.b(),
                instruction.c(),
                instruction.imm(),
                self.constants.len(),
                result.is_some_and(|register| self.tagged.contains(&register)),
                result.and_then(|register| self.admission.roles.get(&register)),
                constant.flatten(),
                header = self.header,
            );
        }
    }
}

/// The held paths of the region: the registers whose value a path of field reads holds at entry (`rooted`), and those with
/// a path of steps (`paths`). A held register keeps the value its path read at entry, which a store to any name on the path
/// could change: a path through a name the region stores is not held.
fn held_paths(instructions: &[WideInstruction], sites: &[FieldSite], header_live: Option<RegisterSet>, objects: &std::collections::BTreeSet<Register>)
    -> (std::collections::BTreeMap<Register, FieldPath>, std::collections::BTreeMap<Register, FieldPath>) {
    let stored_names: std::collections::BTreeSet<quench_runtime::bytecode::Atom> = instructions
        .iter()
        .filter(|instruction| admitted_store(**instruction))
        .map(|instruction| instruction.atom_index())
        .collect();
    let rooted: std::collections::BTreeMap<Register, FieldPath> = held_registers(instructions, sites, header_live, objects)
        .into_iter()
        .filter(|(_, path)| path.steps.iter().all(|(atom, _)| !stored_names.contains(atom)))
        .collect();
    let paths = rooted.iter().filter(|(_, path)| !path.steps.is_empty()).map(|(register, path)| (*register, path.clone())).collect();
    (rooted, paths)
}

/// The Number registers of the region (`Role::Scalar` of Float64) and its tagged registers (a scalar or array element of
/// the tagged representation).
fn register_roles(admission: &Admission<'_>) -> (Vec<Register>, Vec<Register>) {
    let numbers = admission.roles.iter().filter(|(_, role)| **role == Role::Scalar(Representation::Float64)).map(|(register, _)| *register).collect();
    let tagged = admission
        .roles
        .iter()
        .filter(|(_, role)| matches!(role, Role::Scalar(Representation::Tagged) | Role::Array { elements: Representation::Tagged, .. }))
        .map(|(register, _)| *register)
        .collect();
    (numbers, tagged)
}

/// The captures the region stores to (`StoreCapture` at depth zero) and those it only reads.
fn split_stored_captures(captures: Vec<u16>, instructions: &[WideInstruction]) -> (Vec<u16>, Vec<u16>) {
    let stored: std::collections::BTreeSet<u16> = instructions.iter()
        .filter(|instruction| matches!(Operation::<(), ()>::decode(**instruction, DecodeContext::EMPTY), Some(Operation::StoreCapture { .. })) && instruction.capture_depth() == 0)
        .map(|instruction| instruction.capture_slot())
        .collect();
    captures.into_iter().partition(|slot| stored.contains(slot))
}

/// The admission of a region's instructions before any is admitted: nothing yet proved, its allocations boxed.
fn empty_admission<'c>(constants: &'c [Value], instructions: &[WideInstruction]) -> Admission<'c> {
    Admission {
        constants,
        boxed: boxed(instructions),
        roles: std::collections::BTreeMap::new(),
        captures: Vec::new(),
        fields: Vec::new(),
        numbers: std::collections::BTreeMap::new(),
        values: std::collections::BTreeMap::new(),
        field_arrays: std::collections::BTreeMap::new(),
    }
}

/// The names the region stores on a receiver it never rewrites: a store on `this`, or on a register no instruction defines.
fn stored_fixed_names(instructions: &[WideInstruction], written: &std::collections::BTreeSet<Register>) -> std::collections::BTreeSet<(quench_runtime::bytecode::Atom, FieldReceiver)> {
    instructions
        .iter()
        .filter(|instruction| admitted_store(**instruction))
        .filter_map(|instruction| match instruction.field_store_register() {
            None => Some((instruction.atom_index(), FieldReceiver::This)),
            Some(receiver) if !written.contains(&receiver) => Some((instruction.atom_index(), FieldReceiver::Register(receiver))),
            Some(_) => None,
        })
        .collect()
}

/// The tagged registers of the region (`tagged_registers_with_failure`), or the rejection at the instruction that failed.
fn tagged_or_reject(
    instructions: &[WideInstruction],
    constants: &[Value],
    objects: &std::collections::BTreeSet<Register>,
    paths: &std::collections::BTreeMap<Register, FieldPath>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
    header: u32,
) -> Result<std::collections::BTreeSet<Register>, RegionAnalysisFailure> {
    match tagged_registers_with_failure(instructions, constants, &objects.iter().chain(paths.keys()).copied().collect(), dynamic_arrays, header) {
        Ok(tagged) => Ok(tagged),
        Err(failure_offset) => {
            trace_tagged_compares(instructions, constants, header);
            Err(RegionAnalysisFailure::at(
                RegionRejection::UnsupportedInstruction(instructions[failure_offset].op() as u16),
                header,
                failure_offset,
            ))
        }
    }
}

/// Traces the compare jumps of a region whose tagged registers fail (`QUENCH_JS_JIT_OSR_TAGGED_REJECT`).
fn trace_tagged_compares(instructions: &[WideInstruction], constants: &[Value], header: u32) {
    if quench_runtime::trace::Channel::OsrReject.on() {
        for (offset, instruction) in instructions.iter().copied().enumerate().filter(|(_, instruction)| {
            quench_runtime::staged::compare_jump(instruction.op())
        }) {
            let operand = |operand: Operand| {
                let constant = (operand.kind() == Some(OperandKind::Constant))
                    .then(|| constants.get(usize::from(operand.payload())).copied());
                (operand.kind(), operand.payload(), constant.flatten())
            };
            eprintln!(
                "QUENCH_JS_JIT_OSR_TAGGED_REJECT header={header} offset={offset} binary_operator={} equality={:?} number_relation={:?} operand_b={:?} operand_c={:?}",
                instruction.binary_operator_field(),
                quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field()),
                quench_runtime::vm::operations::NumberRelation::from_operator(instruction.binary_operator_field()),
                operand(instruction.operand_b()),
                operand(instruction.operand_c()),
            );
        }
    }
}

/// The held registers' paths, interned as fields the region reads as held (`held`), each with its field index.
fn held_fields(admission: &mut Admission<'_>, paths: std::collections::BTreeMap<Register, FieldPath>) -> std::collections::BTreeMap<Register, (FieldPath, usize)> {
    paths
        .into_iter()
        .map(|(register, path)| {
            let index = intern_field(&mut admission.fields, &path, true);
            (register, (path, index))
        })
        .collect()
}

/// A mutable field is one own-data Number cell. Every same-name read must name that exact unchanged receiver; a different
/// receiver may alias it. Its stores must remain Numbers, so no write can invalidate its view or require a reference barrier.
/// Nested and tagged paths retain snapshot semantics.
fn check_field_stores(
    admission: &Admission<'_>,
    instructions: &[WideInstruction],
    field_stores: &std::collections::BTreeMap<u32, usize>,
    field_store_sites: &[FieldStore],
    stored_fixed: &std::collections::BTreeSet<(quench_runtime::bytecode::Atom, FieldReceiver)>,
    header: u32,
) -> Result<(), RegionAnalysisFailure> {
    for (offset, index) in field_stores {
        let store = &field_store_sites[*index];
        // A read through another receiver the name is stored on is that store's to check.
        let reads = admission.fields.iter().filter(|field| field.atom == store.atom
            && (field.receiver == store.receiver || !stored_fixed.contains(&(field.atom, field.receiver))));
        for field in reads {
            if !store.matches(field) || field.tagged
                || admission.roles.get(&instructions[*offset as usize].register_a()) != Some(&Role::Scalar(Representation::Float64))
            {
                return Err(RegionAnalysisFailure::at(RegionRejection::FieldMutation, header, *offset as usize));
            }
        }
    }
    Ok(())
}

/// The identity branches of the region's instructions, by their PC.
fn identity_branch_map(instructions: &[WideInstruction], constants: &[Value], header: u32) -> std::collections::BTreeMap<u32, IdentityBranch> {
    let mut identity_branches = std::collections::BTreeMap::new();
    for (offset, instruction) in instructions.iter().copied().enumerate() {
        let Some(branch) = identity_branch(instruction, constants) else {
            continue;
        };
        identity_branches.insert(header + offset as u32, branch);
    }
    identity_branches
}

/// The field limits of the region: its fields and its field stores.
fn check_field_limits(admission: &Admission<'_>, field_store_sites: &[FieldStore], backedge: u32) -> Result<(), RegionAnalysisFailure> {
    if admission.fields.len() > MAX_REGION_FIELDS {
        return Err(RegionAnalysisFailure { reason: RegionRejection::FieldLimit, pc: backedge });
    }
    if field_store_sites.len() > MAX_REGION_FIELD_STORES {
        return Err(RegionAnalysisFailure { reason: RegionRejection::FieldStoreLimit, pc: backedge });
    }
    Ok(())
}

/// Entry-snapshot reads require a stable receiver. Direct one-step reads can instead probe the current receiver at each
/// instruction; nested paths, held paths, and field-backed arrays retain the entry-snapshot contract.
fn check_read_receivers(
    admission: &Admission<'_>,
    instructions: &[WideInstruction],
    field_reads: &std::collections::BTreeMap<u32, usize>,
    dynamic_field_reads: &std::collections::BTreeMap<u32, usize>,
    header: u32,
) -> Result<(), RegionAnalysisFailure> {
    if let Some((field, write_offset)) = admission.fields.iter().enumerate().find_map(|(index, field)| {
        let FieldReceiver::Register(register) = field.receiver else { return None };
        let write_offset = instructions
            .iter()
            .position(|instruction| instruction.defined_register() == Some(register))?;
        let uses: Vec<u32> = field_reads
            .iter()
            .filter_map(|(offset, used)| (*used == index).then_some(*offset))
            .collect();
        (!uses.is_empty() && uses.iter().any(|offset| !dynamic_field_reads.contains_key(offset)))
            .then_some((field, write_offset))
    }) {
        if quench_runtime::trace::Channel::OsrReject.on() {
            eprintln!(
                "QUENCH_JS_JIT_OSR_FIELD_REJECT header={header} reason=read_receiver_redefined atom={} receiver={:?} write_offset={write_offset}",
                field.atom,
                field.receiver,
            );
        }
        return Err(RegionAnalysisFailure::at(RegionRejection::FieldMutation, header, write_offset));
    }
    Ok(())
}

/// The role limits of the region: its registers, which must lie below `registers`, and its captures.
fn check_role_limits(admission: &Admission<'_>, registers: usize, backedge: u32) -> Result<(), RegionAnalysisFailure> {
    if admission.roles.keys().any(|register| usize::from(*register) >= registers)
        || admission.roles.len() > MAX_REGION_REGISTERS
    {
        return Err(RegionAnalysisFailure { reason: RegionRejection::RegisterLimit, pc: backedge });
    }
    if admission.captures.len() > MAX_REGION_CAPTURES {
        return Err(RegionAnalysisFailure { reason: RegionRejection::CaptureLimit, pc: backedge });
    }
    Ok(())
}

/// The arrays the region indexes: the registers of array role that are no dynamic array and are indexed, then each held
/// array register a field's value is read from (`field_arrays`).
fn array_uses(
    admission: &Admission<'_>,
    instructions: &[WideInstruction],
    dynamic_arrays: &std::collections::BTreeSet<Register>,
    held: &std::collections::BTreeMap<Register, (FieldPath, usize)>,
    backedge: u32,
) -> Result<Vec<ArrayUse>, RegionAnalysisFailure> {
    let mut arrays: Vec<ArrayUse> = admission
        .roles
        .iter()
        .filter_map(|(register, role)| match role {
            Role::Array { written, .. }
                if !dynamic_arrays.contains(register)
                    && instructions.iter().any(|instruction| {
                    quench_runtime::staged::indexes_receiver(instruction.op())
                        && object_reads(*instruction) == Some(*register)
                }) => Some(ArrayUse { register: *register, written: *written, field: None }),
            Role::Scalar(_) | Role::Array { .. } => None,
        })
        .collect();
    for (register, written) in &admission.field_arrays {
        // A held register read as an object only by field reads indexes nothing.
        if !instructions.iter().any(|instruction| {
            quench_runtime::staged::indexes_receiver(instruction.op())
                && object_reads(*instruction) == Some(*register)
        }) {
            continue;
        }
        arrays.push(ArrayUse { register: *register, written: *written, field: Some(held[register].1) });
    }
    if arrays.len() > MAX_REGION_ARRAYS {
        return Err(RegionAnalysisFailure { reason: RegionRejection::ArrayLimit, pc: backedge });
    }
    Ok(arrays)
}

/// A loaded value's role: boxed where its register is tagged, else the number it defines.
fn admit_loaded(admission: &mut Admission<'_>, instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>) -> Option<()> {
    if tagged.contains(&instruction.result_register()) { admission.tagged(instruction.result_register()) }
    else { admission.result(instruction).map(drop) }
}
fn admit(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    constants: &[Value],
    tagged: &std::collections::BTreeSet<Register>,
    defined_registers: &std::collections::BTreeSet<Register>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    match admit_value_row(admission, instruction, tagged) {
        Some(admitted) => admitted,
        None => match admit_object_row(admission, instruction, tagged, defined_registers, dynamic_arrays) {
            Some(admitted) => admitted,
            None => admit_control_row(admission, instruction, constants, tagged),
        },
    }
}

/// Admits a value row (constant loads, moves, capture reads, Number arithmetic, conversions, increments and unary operators),
/// or `None` where the instruction is none of them.
fn admit_value_row(admission: &mut Admission<'_>, instruction: WideInstruction, tagged: &std::collections::BTreeSet<Register>) -> Option<Option<()>> {
    match instruction.op() {
        opcode if quench_runtime::staged::loads_constant(opcode) => Some(admit_constant_load(admission, instruction, tagged)),
        _ if is_move_row(instruction) => Some(admit_move(admission, instruction, tagged)),
        opcode if quench_runtime::staged::reads_capture(opcode) => Some(admit_capture_read(admission, instruction, tagged)),
        opcode if quench_runtime::staged::computes_arithmetic(opcode) => Some(admit_arithmetic(admission, instruction)),
        opcode if quench_runtime::staged::converts_numeric(opcode) => Some(admit_number_result(admission, instruction)),
        opcode if quench_runtime::staged::increments(opcode) => Some(admit_increment(admission, instruction)),
        opcode if quench_runtime::staged::computes_unary(opcode) => Some(admit_unary(admission, instruction, tagged)),
        _ => None,
    }
}

fn admit_constant_load(admission: &mut Admission<'_>, instruction: WideInstruction, tagged: &std::collections::BTreeSet<Register>) -> Option<()> {
    let index = instruction.constant_index();
    if tagged.contains(&instruction.result_register()) {
        admission.any_constant(index)?;
        admission.tagged(instruction.result_register())?;
    } else {
        admission.constant(index)?;
        admission.result(instruction)?;
    }
    Some(())
}

fn admit_move(admission: &mut Admission<'_>, instruction: WideInstruction, tagged: &std::collections::BTreeSet<Register>) -> Option<()> {
    if tagged.contains(&instruction.result_register()) {
        admission.tagged(instruction.result_register())?;
        admission.tagged(instruction.register_b())?;
    } else {
        admission.result(instruction)?;
        admission.number(instruction.register_b())?;
    }
    Some(())
}

fn admit_capture_read(admission: &mut Admission<'_>, instruction: WideInstruction, tagged: &std::collections::BTreeSet<Register>) -> Option<()> {
    (instruction.capture_depth() == 0 && instruction.result_flags() == 0).then_some(())?;
    admit_loaded(admission, instruction, tagged)?;
    let slot = instruction.capture_slot();
    if !admission.captures.contains(&slot) {
        admission.captures.push(slot);
    }
    Some(())
}

fn admit_arithmetic(admission: &mut Admission<'_>, instruction: WideInstruction) -> Option<()> {
    if number_comparison(instruction).is_some() {
        (instruction.result_flags() == 0).then_some(())?;
        admission.tagged(instruction.result_register())?;
    } else {
        arithmetic(instruction, instruction.binary_operator())?;
        admission.result(instruction)?;
    }
    admission.source(instruction.operand_b())?;
    admission.source(instruction.operand_c())?;
    Some(())
}

fn admit_number_result(admission: &mut Admission<'_>, instruction: WideInstruction) -> Option<()> {
    admission.result(instruction)?;
    admission.number(instruction.register_b())?;
    Some(())
}

fn admit_increment(admission: &mut Admission<'_>, instruction: WideInstruction) -> Option<()> {
    instruction.boolean_flag()?;
    admission.result(instruction)?;
    admission.number(instruction.register_b())?;
    Some(())
}

fn admit_unary(admission: &mut Admission<'_>, instruction: WideInstruction, tagged: &std::collections::BTreeSet<Register>) -> Option<()> {
    if reads_type(instruction) && tagged.contains(&instruction.result_register()) {
        admission.tagged(instruction.result_register())?;
        admission.tagged(instruction.register_b())?;
    } else {
        unary(instruction, instruction.unary_operator())?;
        admission.result(instruction)?;
        admission.number(instruction.register_b())?;
    }
    Some(())
}

/// Admits an object row (coercions, element and field reads and writes, binding and name reads, allocations and environment
/// reads), or `None` where the instruction is none of them.
fn admit_object_row(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
    defined_registers: &std::collections::BTreeSet<Register>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
) -> Option<Option<()>> {
    match instruction.op() {
        // An array the entry guard proved is an object passes.
        opcode if quench_runtime::staged::requires_object_coercible(opcode) => Some(admit_coercible(admission, instruction, dynamic_arrays)),
        opcode if quench_runtime::staged::reads_element(opcode) => Some(admit_element_read(admission, instruction, tagged, dynamic_arrays)),
        // Its field is the region's (`LoopRegion::field_reads`).
        opcode if quench_runtime::staged::reads_named_field(opcode) => Some(admit_loaded(admission, instruction, tagged)),
        // A tagged value is stored as the lane's element store takes it. A value the loop does not define is an
        // unchanged entry value, which may be any tagged value (`admit_stored`), as a field store's is.
        opcode if quench_runtime::staged::writes_element(opcode) => Some(admit_element_write(admission, instruction, tagged, defined_registers, dynamic_arrays)),
        _ if admitted_store(instruction) => Some(admit_field_store(admission, instruction, tagged, defined_registers)),
        // A capture's or global's store runs as the binding's own (`Lowering::global_cell`), and a binding it does not take
        // leaves; the entry snapshot holds no slot the region stores (`stored_captures`).
        _ if stores_binding(instruction) => Some(admit_binding_store(admission, instruction, tagged, defined_registers)),
        _ => admit_name_or_allocation_row(admission, instruction, tagged),
    }
}

/// Admits a name read, an allocation, a defined array element or an environment slot's read, or `None` where the instruction is
/// none of them.
fn admit_name_or_allocation_row(admission: &mut Admission<'_>, instruction: WideInstruction, tagged: &std::collections::BTreeSet<Register>) -> Option<Option<()>> {
    match instruction.op() {
        // A global binding's read (`Vm::global_reads_in_lane`), a Number where arithmetic reads it.
        opcode if quench_runtime::staged::reads_name(opcode) => Some(admit_name_read(admission, instruction, tagged)),
        // A literal or construction allocates without collecting, a due collection leaving
        // first; its arguments and elements pass boxed.
        _ if instruction.op().allocates() => Some(admit_allocation(admission, instruction)),
        // Its literal's allocation writes it (`Allocation::ArrayOf`).
        opcode if quench_runtime::staged::defines_array_element(opcode) => Some(Some(())),
        opcode if quench_runtime::staged::reads_environment_slot(opcode) => Some(admit_environment_read(admission, instruction, tagged)),
        _ => None,
    }
}

fn admit_coercible(admission: &mut Admission<'_>, instruction: WideInstruction, dynamic_arrays: &std::collections::BTreeSet<Register>) -> Option<()> {
    if !dynamic_arrays.contains(&instruction.register_b()) {
        admission.array(instruction.register_b(), false)?;
    }
    Some(())
}

fn admit_element_read(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    admit_loaded(admission, instruction, tagged)?;
    let base = instruction.operand_b().register_index()?;
    // A dynamic array takes no register role (`LoopRegion::dynamic_arrays`).
    if !dynamic_arrays.contains(&base) {
        admission.array(base, false)?;
    }
    admission.source(instruction.operand_c())?;
    Some(())
}

fn admit_element_write(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
    defined_registers: &std::collections::BTreeSet<Register>,
    dynamic_arrays: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    admit_stored(admission, instruction.register_a(), tagged, defined_registers)?;
    if !dynamic_arrays.contains(&instruction.register_b()) {
        admission.array(instruction.register_b(), true)?;
    }
    admission.number(instruction.register_c())?;
    Some(())
}

fn admit_field_store(
    admission: &mut Admission<'_>,
    instruction: WideInstruction,
    tagged: &std::collections::BTreeSet<Register>,
    defined_registers: &std::collections::BTreeSet<Register>,
) -> Option<()> {
    let value_register = instruction.register_a();
    // An unchanged entry value can be any tagged value. The VM logs a register
    // receiver in the generational barrier before native writes begin.
    admit_stored(admission, value_register, tagged, defined_registers)?;
    if let Some(receiver) = instruction.field_store_register() {
        admission.tagged(receiver)?;
    }
    Some(())
}

fn admit_name_read(admission: &mut Admission<'_>, instruction: WideInstruction, tagged: &std::collections::BTreeSet<Register>) -> Option<()> {
    (instruction.result_flags() == 0).then_some(())?;
    admit_loaded(admission, instruction, tagged)?;
    Some(())
}

fn admit_allocation(admission: &mut Admission<'_>, instruction: WideInstruction) -> Option<()> {
    (instruction.result_flags() == 0).then_some(())?;
    admission.tagged(instruction.result_register())?;
    Some(())
}

fn admit_environment_read(admission: &mut Admission<'_>, instruction: WideInstruction, tagged: &std::collections::BTreeSet<Register>) -> Option<()> {
    if instruction.result_flags() != 0
        || instruction.returns_from_frame()
        || instruction.numeric_local_target().is_some()
    {
        return None;
    }
    admit_loaded(admission, instruction, tagged)?;
    Some(())
}

/// Admits a control row: the instructions the interpreter runs at their exact PC, jumps and returns, a comparison jump and
/// a truthiness test. Any other instruction is rejected.
fn admit_control_row(admission: &mut Admission<'_>, instruction: WideInstruction, constants: &[Value], tagged: &std::collections::BTreeSet<Register>) -> Option<()> {
    match instruction.op() {
        // The interpreter runs every other instruction at its exact PC, with the whole state
        // written back (binding lookup, calls, allocation, GC, throws).
        _ if exits_before_effects(instruction) => Some(()),
        // A return leaves the loop: the lane resumes at it with the state written back, and
        // runs it.
        opcode if quench_runtime::staged::returns(opcode) || quench_runtime::staged::jumps(opcode) => Some(()),
        _ if comparison_jump(instruction) => admit_comparison(admission, instruction, constants, tagged),
        _ if is_truthiness_row(instruction) => admit_truthiness(admission, instruction, tagged),
        _ => None,
    }
}

/// Admits a comparison jump: an identity or strict constant test admits its tagged operand, an (in)equality of tagged values
/// boxes its Number operand, and any other comparison admits its operands as sources.
fn admit_comparison(admission: &mut Admission<'_>, instruction: WideInstruction, constants: &[Value], tagged: &std::collections::BTreeSet<Register>) -> Option<()> {
    if let Some(branch) = identity_branch(instruction, constants) {
        admission.tagged(branch.register)?;
    } else if let Some((register, constant)) = tagged_constant_compare(instruction, constants, tagged) {
        admission.tagged(register)?;
        admission.constant(constant)?;
    } else if let Some((register, constant)) = strict_constant_test(instruction, constants) {
        admission.tagged(register)?;
        admission.any_constant(constant)?;
    } else if let Some((left, right)) = tagged_equality(instruction, tagged, admission) {
        // An (in)equality of tagged values, which boxes a Number operand.
        for register in [left, right] {
            if !matches!(admission.roles.get(&register), Some(Role::Scalar(Representation::Float64))) {
                admission.tagged(register)?;
            }
        }
    } else {
        admission.source(instruction.operand_b())?;
        admission.source(instruction.operand_c())?;
    }
    Some(())
}

/// A strict or equality comparison of a tagged register with a Number constant: the register and the constant's index.
fn tagged_constant_compare(instruction: WideInstruction, constants: &[Value], tagged: &std::collections::BTreeSet<Register>) -> Option<(Register, usize)> {
    match (
        instruction.operand_b().kind(),
        instruction.operand_c().kind(),
    ) {
        (Some(OperandKind::Register), Some(OperandKind::Constant)) => Some((
            instruction.operand_b().payload(),
            usize::from(instruction.operand_c().payload()),
        )),
        (Some(OperandKind::Constant), Some(OperandKind::Register)) => Some((
            instruction.operand_c().payload(),
            usize::from(instruction.operand_b().payload()),
        )),
        _ => None,
    }
    .filter(|(register, constant)| {
        quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field())
            .is_some_and(|(strict, _)| strict)
            && tagged.contains(register)
            && constants.get(*constant).and_then(|value| value.as_number()).is_some()
    })
}

/// The two registers of an (in)equality whose either operand is tagged (or a Number held boxed), where both are registers.
fn tagged_equality(instruction: WideInstruction, tagged: &std::collections::BTreeSet<Register>, admission: &Admission<'_>) -> Option<(Register, Register)> {
    let (Some(left), Some(right)) = (instruction.operand_b().register_index(), instruction.operand_c().register_index()) else { return None };
    (quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field()).is_some()
        && [left, right].iter().any(|register| {
            tagged.contains(register) || matches!(admission.roles.get(register), Some(Role::Scalar(Representation::Tagged)))
        }))
        .then_some((left, right))
}

fn admit_truthiness(admission: &mut Admission<'_>, instruction: WideInstruction, tagged: &std::collections::BTreeSet<Register>) -> Option<()> {
    let register = instruction.register_a();
    // A tagged value's truthiness is decided natively where the value alone
    // decides it; any other value exits.
    if tagged.contains(&register) {
        admission.tagged(register)?;
    } else {
        admission.number(register)?;
    }
    Some(())
}

/// The observations a compilation starts from: the holderless own-data field reads
/// the native OSR reader may load directly, by region field index.
pub(crate) struct Observation<'a> {
    pub(crate) native_field_loads: &'a [Vec<NativeFieldLoad>],
    /// The own entries of each store site whose receiver the region redefines
    /// (`LoopRegion::dynamic_field_stores`), by cache site: the shapes its in-place arms take.
    pub(crate) store_loads: &'a [(u16, Vec<NativeFieldLoad>)],
    /// The registers holding arrays whose sampled elements were all int32s, or all Numbers, at
    /// entry, with that type: reads through them have it, leaving where one does not.
    pub(crate) number_arrays: &'a [(Register, quench_runtime::typed_ir::Type)],
    /// The element reads that left again after their observation widened to Numbers: typed no more.
    pub(crate) abandoned: &'a [usize],
    /// The registers holding int32s at entry, whose loop may keep them as int32s where every
    /// definition in it yields one (`RegionSpecializer::int_entries`).
    pub(crate) int_entries: &'a [(Register, quench_runtime::typed_ir::IntRange)],
    /// The depth-zero capture slots holding typed arrays when compiled: a loop's array read
    /// through such a capture is viewed as a typed array (`LoopArray::views`).
    pub(crate) typed_captures: &'a [u16],
    /// The type each register held where the compile began, by register (`Type::INT32` for an int32,
    /// `Type::NUMBER` for another Number, `Type::ANY` otherwise); a register past the slice is `Type::ANY`.
    pub(crate) entry_types: &'a [Type],
    /// The registers holding strings where the compile began: a loop's element read through one
    /// takes the string row, with no hoisted view (`RegionSpecializer::string_entries`).
    pub(crate) string_entries: &'a [Register],
    /// What each instruction of the region, from its header, met where its int32 handler
    /// declined (`Vm::region_operand_kinds`): the feedback the representations start from,
    /// which the sample of the live registers above completes.
    pub(crate) operand_kinds: &'a [crate::dispatch_fast::operand_feedback::OperandKinds],
    /// The typed array kind each instruction of the region, from its header, observed where its
    /// interpreter record is a typed element row (`dispatch_fast::is_typed_element_row`): an element
    /// row no loop entry proves then proves the view for that kind alone (`base_region::function::typed_rows`).
    pub(crate) typed_rows: &'a [Option<quench_runtime::tier_surface::TypedArrayKind>],
    /// The depth-zero capture slots holding int32s when compiled: a read of such a capture
    /// takes the checked integer view where its uses are integer arithmetic.
    pub(crate) int_captures: &'a [u16],
    /// The typed arrays the region's arrays hold at entry, by register (`Vm::typed_array_kind`):
    /// an array read or written through one is viewed at that kind, one arm per access instead of
    /// `typed_elements::by_word`'s walk over every kind (`LoopArray::views`).
    pub(crate) typed_kinds: &'a [(Register, quench_runtime::tier_surface::TypedArrayKind)],
    /// Whether loops may version their bounds on entry (`RegionPlan::entry_bounds`).
    pub(crate) entry_bounds: bool,
    /// Per inlined frame of the region (`Inlining::frames`), the dense capture slots of its
    /// callee's environment (`Vm::callee_capture_slots`): where the frame's own capture reads
    /// load, its identity guard fixing the environment.
    pub(crate) frame_captures: &'a [(usize, usize)],
    /// The construct plan each construction record holds now, by function and PC
    /// (`VmFacts::construct_plans`).
    pub(crate) construct_plans: Option<&'a dyn Fn(u32, u32) -> Option<super::ScalarConstructPlan>>,
}


/// A definition of a tracked register: its value at entry, by its index in
/// `LoopRegion::entry_registers`, or the instruction at a PC offset from the header.
type Definition = usize;

/// The region's values as webs: the definitions that reach a common read (an operand, or a
/// register written back where native code leaves) form one web, which native code holds in
/// one SSA variable with one representation. A register reused for unrelated values (an
/// index, then an element) gets a web for each, so one does not widen the other. Definitions
/// are bits of one state (`quench_runtime::webs`): the entry values first, then one per instruction.
struct Webs {
    /// The definitions reaching each instruction, by PC offset (`Reaching::reached`: those
    /// reachable from the header before an exact-PC VM exit).
    flow: quench_runtime::webs::Reaching,
    /// Per register, the definitions that write it, as a state's bits.
    written: std::collections::BTreeMap<Register, Vec<u64>>,
    /// Union-find over definitions.
    sets: quench_runtime::webs::DefSets,
    /// Per leave PC and live register, a definition of the web written back there.
    leaves: std::collections::BTreeMap<(u32, Register), Definition>,
    /// Whether the value a register holds at entry is read (its web reaches a read).
    entry_read: Vec<bool>,
}

impl Webs {
    fn find(&self, definition: Definition) -> Definition {
        self.sets.find(definition)
    }

    fn union(&mut self, left: Definition, right: Definition) {
        self.sets.union(left, right);
    }

    /// The definitions there are.
    fn definitions(&self) -> usize {
        self.sets.len()
    }

    /// Whether control from the header reaches the instruction at `offset`.
    fn reachable(&self, offset: usize) -> bool {
        self.flow.reached[offset]
    }

    /// The definitions of `register` reaching the instruction at `offset`, ascending.
    fn reaching(&self, offset: usize, register: Register) -> Vec<Definition> {
        let Some(written) = self.written.get(&register) else { return Vec::new() };
        let row = self.flow.row(offset);
        quench_runtime::webs::members(written).filter(|definition| quench_runtime::webs::has(row, *definition)).collect()
    }

    /// The web `register` holds before the instruction at `pc`; a PC no path from the header
    /// reaches reads the entry value.
    fn read(&self, region: &LoopRegion, pc: u32, register: Register) -> Definition {
        let entry = || region.entry_registers().position(|number| number == register).unwrap_or(0);
        let definition = self.reaching((pc - region.header) as usize, register).first().copied().unwrap_or_else(entry);
        self.find(definition)
    }


    /// The register a web's definitions write: every definition reaching a common read
    /// writes the register read.
    fn register(&self, region: &LoopRegion, web: Definition) -> Register {
        match region.entry_register(web) {
            Some(register) => register,
            None => number_definition(region.instructions[web - region.entry_count()])
                .expect("a web's definitions write Number registers"),
        }
    }

    /// The web of the instruction at `pc`'s result.
    fn defined(&self, region: &LoopRegion, pc: u32) -> Definition {
        self.find(region.entry_count() + (pc - region.header) as usize)
    }
}

/// The Number registers an instruction reads.
pub(crate) fn number_reads(instruction: WideInstruction) -> Vec<Register> {
    if exits_before_effects(instruction) || reads_type(instruction) || !instruction.op().reads_values() {
        return Vec::new();
    }
    instruction.value_registers().collect()
}

/// SSA operands and their semantic requirements. Entry-pinned heap views have
/// their own guard plan; other receivers read a guest register here.
fn value_reads(region: &LoopRegion, offset: usize) -> Vec<(Register, Type)> {
    let instruction = region.instructions[offset];
    let pc = region.header + offset as u32;
    let expected = expected_number_type(region, instruction, pc);
    let mut reads: Vec<_> = number_reads(instruction).into_iter().map(|register| (register, expected)).collect();
    if reads_type(instruction) {
        reads.push((instruction.register_b(), Type::ANY));
    }
    if let Some(register) = object_reads(instruction) {
        if object_read_is_dynamic(region, instruction, offset, register) { reads.push((register, Type::ANY)); }
    }
    if admitted_store(instruction) {
        let store = region.field_stores.get(&(offset as u32)).map(|index| &region.field_store_sites[*index]);
        let expected = store.map_or(Type::ANY, |store| region.field_store_type(store));
        reads.push((instruction.register_a(), expected));
    }
    reads
}

/// The type a Number read of `instruction` expects: Number, or Any where the instruction reads any value (a move, a truthiness
/// test, an identity branch, or a strict test against a Number constant).
fn expected_number_type(region: &LoopRegion, instruction: WideInstruction, pc: u32) -> Type {
    let strict_number_test = quench_runtime::staged::compare_jump(instruction.op())
        && quench_runtime::vm::operations::equality_operator(instruction.binary_operator_field()).is_some_and(|(strict, _)| strict)
        && [instruction.operand_b(), instruction.operand_c()].iter().any(|operand| operand.kind() == Some(OperandKind::Constant));
    if is_move_row(instruction) || is_truthiness_row(instruction)
        || region.identity_branches.contains_key(&pc) || strict_number_test {
        Type::ANY
    } else {
        Type::NUMBER
    }
}

/// Whether the object `register` the instruction at `offset` reads is read dynamically (through the receiver's current slot,
/// or as an array the region does not hold as one).
fn object_read_is_dynamic(region: &LoopRegion, instruction: WideInstruction, offset: usize, register: Register) -> bool {
    match instruction.op() {
        opcode if quench_runtime::staged::reads_named_field(opcode) => region.dynamic_field_reads.contains_key(&(offset as u32)),
        opcode if quench_runtime::staged::reads_element(opcode) => region.dynamic_arrays.contains(&register)
            || !region.arrays.iter().any(|array| array.register == register),
        _ if instruction.field_store_register().is_some() => region.dynamic_field_stores.contains_key(&(offset as u32)),
        _ => region.dynamic_arrays.contains(&register),
    }
}

/// Whether `instruction` is a register move, by its staged row (`Operation::Move`).
fn is_move_row(instruction: WideInstruction) -> bool {
    matches!(Operation::<(), ()>::decode(instruction, DecodeContext::EMPTY), Some(Operation::Move { .. }))
}

/// Whether `instruction` jumps on its register's truthiness, by its staged row (`Operation::JumpIf`).
fn is_truthiness_row(instruction: WideInstruction) -> bool {
    matches!(Operation::<(), ()>::decode(instruction, DecodeContext::EMPTY), Some(Operation::JumpIf { .. }))
}

/// Whether `instruction` reads a capture, by its staged row (`Operation::LoadCapture`, which the
/// row decodes only where the instruction has no result flags).
fn is_load_capture_row(instruction: WideInstruction) -> bool {
    matches!(Operation::<(), ()>::decode(instruction, DecodeContext::EMPTY), Some(Operation::LoadCapture { .. }))
}

/// The value register an instruction defines, numeric or tagged.
fn number_definition(instruction: WideInstruction) -> Option<Register> {
    instruction.op().defines_loop_result().then(|| instruction.result_register())
}

/// The instructions this tier lowers to native code (`admit`): those of the lane specializer's
/// (`lane_region::Lowering::instruction`) that a loop's entry facts support.
/// Every other one leaves at its exact PC before its effects and the interpreter runs its own
/// definition, so the tier covers every opcode; analysis and emission keep that boundary.
fn lowered_natively(instruction: WideInstruction) -> bool {
    let op = instruction.op();
    admitted_store(instruction) || stores_binding(instruction) || if comparison_jump(instruction) {
        // A conditional jump only on a relation or a bitwise and, so one on `in` or
        // `instanceof` is an exit.
        quench_runtime::vm::operations::NumberRelation::from_operator(instruction.binary_operator_field())
            .is_some() || bitwise_condition(instruction).is_some()
    } else {
        op.lowers_in_loop()
    }
}

/// The registers an allocation of `instructions` defines, which also hold the Numbers a
/// register reuse writes to them.
fn boxed(instructions: &[WideInstruction]) -> std::collections::BTreeSet<Register> {
    instructions.iter().filter(|instruction| instruction.op().allocates()).map(|instruction| instruction.result_register()).collect()
}

/// A `typeof` of its operand: the type-name index or a fused test (`bytecode::typeof_test`).
fn reads_type(instruction: WideInstruction) -> bool {
    quench_runtime::staged::computes_unary(instruction.op()) && (instruction.unary_operator() == quench_runtime::bytecode::UNARY_TYPEOF_INDEX
        || quench_runtime::bytecode::typeof_test(instruction.unary_operator()).is_some())
}

fn exits_before_effects(instruction: WideInstruction) -> bool { !lowered_natively(instruction) }

/// The register a native run defines at an instruction: an exit's definition is the VM's.
fn native_definition(at: WideInstruction) -> Option<Register> { at.defined_register().filter(|_| lowered_natively(at)) }

/// The most successors an instruction has: a conditional jump's taken and fall-through PCs.
const MAX_SUCCESSORS: usize = 2;

/// The region PCs control continues at from the instruction at `pc`, and the PCs outside it
/// where the lane resumes; as lowered.
fn successors(region: &LoopRegion, pc: u32) -> Vec<u32> {
    let instruction = region.instructions[(pc - region.header) as usize];
    if exits_before_effects(instruction) {
        return Vec::new();
    }
    let mut successors = Vec::with_capacity(MAX_SUCCESSORS);
    quench_runtime::bytecode::for_each_instruction_successor(pc as usize, instruction, |successor| {
        successors.push(successor as u32);
    });
    successors
}

fn webs(region: &LoopRegion) -> Webs {
    use std::collections::{BTreeMap, BTreeSet};
    let count = region.instructions.len();
    let entries = region.entry_count();
    let bits = entries + count;
    let words = bits.div_ceil(quench_runtime::bitset::WORD_BITS);
    let (written, seed) = written_definitions(region, entries, words);
    let flow = solve_flow(region, entries, bits, &written, &seed);
    let mut webs = Webs { flow, written, sets: quench_runtime::webs::DefSets::new(bits), leaves: BTreeMap::new(), entry_read: vec![false; entries] };
    let mut reads: Vec<Definition> = Vec::new();
    for offset in 0..count {
        if !webs.reachable(offset) {
            continue;
        }
        let pc = region.header + offset as u32;
        for (register, _) in value_reads(region, offset) {
            let definitions = webs.reaching(offset, register);
            unify(&mut webs, definitions, &mut reads);
        }
        // Native code may leave at any instruction of the region, before its effects, and
        // resumes the lane where a jump leaves the region; each writes back what is live.
        record_leave(region, &mut webs, (offset, entries), (pc, false), &mut reads);
        for successor in successors(region, pc).into_iter().filter(|pc| !inside(region, *pc)) {
            // A fallthrough exit sees this instruction's completed definition;
            // an exit before its effects sees the incoming web instead.
            record_leave(region, &mut webs, (offset, entries), (successor, true), &mut reads);
        }
    }
    let read_webs: BTreeSet<Definition> = reads.iter().map(|definition| webs.find(*definition)).collect();
    webs.entry_read = (0..entries).map(|entry| read_webs.contains(&webs.find(entry))).collect();
    webs
}

/// Whether `pc` lies in the region's span, from its header to its backedge.
fn inside(region: &LoopRegion, pc: u32) -> bool {
    (region.header..=region.backedge).contains(&pc)
}

/// The definitions that write each register, as the bits of a state (`Webs::written`), and the seed of the flow: the
/// definitions the entry registers hold at the header.
fn written_definitions(region: &LoopRegion, entries: usize, words: usize) -> (std::collections::BTreeMap<Register, Vec<u64>>, Vec<u64>) {
    let mut written: std::collections::BTreeMap<Register, Vec<u64>> = std::collections::BTreeMap::new();
    let mut seed = vec![0; words];
    for (index, register) in region.entry_registers().enumerate() {
        quench_runtime::webs::set(written.entry(register).or_insert_with(|| vec![0; words]), index);
        quench_runtime::webs::set(&mut seed, index);
    }
    for (offset, instruction) in region.instructions.iter().enumerate() {
        if let Some(register) = number_definition(*instruction) {
            quench_runtime::webs::set(written.entry(register).or_insert_with(|| vec![0; words]), entries + offset);
        }
    }
    (written, seed)
}

/// The definitions reaching each instruction of the region (`quench_runtime::webs::solve`).
fn solve_flow(region: &LoopRegion, entries: usize, bits: usize, written: &std::collections::BTreeMap<Register, Vec<u64>>, seed: &[u64]) -> quench_runtime::webs::Reaching {
    // An instruction's definition replaces every other of its register.
    let transfer = |offset: usize, out: &mut [u64]| if let Some(register) = number_definition(region.instructions[offset]) {
        for (word, kill) in out.iter_mut().zip(&written[&register]) { *word &= !kill; }
        quench_runtime::webs::set(out, entries + offset);
    };
    let next = |offset: usize, deliver: &mut dyn FnMut(quench_runtime::webs::Next)| for pc in successors(region, region.header + offset as u32) {
        deliver(if inside(region, pc) { quench_runtime::webs::Next::Row((pc - region.header) as usize) } else { quench_runtime::webs::Next::Leave(pc) });
    };
    quench_runtime::webs::solve(region.instructions.len(), bits, seed, &transfer, &next, false)
}

/// Unifies the definitions a read reaches into one web, recording the read in `reads`; `None` where they join no web.
fn unify(webs: &mut Webs, definitions: Vec<Definition>, reads: &mut Vec<Definition>) -> Option<Definition> {
    let first = webs.sets.join_all(definitions)?;
    reads.push(first);
    Some(first)
}

/// Records the web written back at a leave: at the PC `at` (`pc_after`: its successor after the instruction at `offset`, else
/// the instruction's own PC), each entry register live there gets the web of its definitions reaching the instruction.
fn record_leave(region: &LoopRegion, webs: &mut Webs, (offset, entries): (usize, usize), (at, after): (u32, bool), reads: &mut Vec<Definition>) {
    let instruction = region.instructions[offset];
    for register in region.entry_registers().filter(|register| region.is_live(at, *register)) {
        let mut definitions: std::collections::BTreeSet<Definition> = if after && number_definition(instruction) == Some(register) {
            std::collections::BTreeSet::from([entries + offset])
        } else {
            webs.reaching(offset, register).into_iter().collect()
        };
        if let Some(previous) = webs.leaves.get(&(at, register)) {
            definitions.insert(*previous);
        }
        if let Some(first) = unify(webs, definitions.into_iter().collect(), reads) {
            webs.leaves.insert((at, register), first);
        }
    }
}

