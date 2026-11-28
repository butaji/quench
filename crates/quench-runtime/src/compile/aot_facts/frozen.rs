//! Frozen facts: a binding or a named field the program writes exactly once, with an immediate, in the body that runs the
//! top-level code once (the root, or the CommonJS wrapper's body: `identity::once_body`; "the root" below), where that store
//! dominates every read of the key. Such a value never changes after the store, so a frozen image folds it at each read
//! (`AotFacts::dominated_root_store`). The decision lives here, over the closed world's own call graph and dominators, so no
//! tier re-derives it.
//!
//! The fact for a key `K` holds when all of these hold in the closed world (`World::Closed`, which `analyze` returns only once
//! `gate::verify` has checked it):
//! - Single write. The program's flows record exactly one write of `K` (fields: one write of the name, on any object). A write
//!   the census cannot follow (`Census::wild`) reaches the key and kills the fact.
//! - Root store. That one write is in that body and reached from its entry. Its source register holds an
//!   immediate constant loaded in the same basic block, with no write of the register between, so the stored value is that
//!   constant on every path to the store.
//! - Dominance. Every read of `K` (`FunctionFlow::key_reads`) runs after the store. A read in the root must be dominated by the
//!   store's block (or follow it in the same block). A read in another function must run only after the store: that function
//!   is not a seed (`gate::seeds`: a root, a constructor, an accessor, an escaped or named closure, a Module's declaration), and
//!   every call it may be reached by is made in the root after the store, or from a function that itself runs only after it.
//!
//! Each argument is a greatest fixpoint: a function is late until one of its calls may run before the store.

use std::collections::{BTreeMap, BTreeSet};

use crate::bytecode::{Constant, Successors};
use crate::staged::Operation;
use crate::typed_ir::{Cell, FactKey, Type};
use crate::value::Value;
use super::blocks::Blocks;
use super::census::Census;
use super::escapes::Escapes;
use super::flow::{FunctionFlow, Target};
use super::gate::{self, World};
use super::types::targets;
use super::value::{Key, Word};
use super::AotFacts;
#[cfg(not(stencil_build))]
#[allow(unused_imports)]
use crate::staged::glue_prelude::*;

/// The single store of a frozen key: the store of an immediate in the body that runs the top-level code once (the root, or the
/// CommonJS wrapper's body, `identity::once_body`), which dominates every read of the key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RootStore {
    /// The function the store lies in: the body that runs once (`identity::once_body`).
    pub function: u32,
    /// The store's PC in `function`.
    pub pc: u32,
    /// The cell the solve settled for the value the store writes.
    pub cell: Cell,
    /// The immediate the store writes (a number, a Boolean, `null` or `undefined`), which the block of the store loads.
    pub value: Value,
}

impl AotFacts {
    /// The root store that dominates every read of `key`, when the closed world writes `key` exactly once, with an immediate,
    /// before any code that reads it can run (this module's header states the rules). A field's key is the name's: a read or a
    /// store of any object's property of that name counts, so the store fixes the value every store of the name writes; it does
    /// not say which object holds a read's value, so a read still resolves its holder. None in an open world, and for any key
    /// the rules do not hold.
    pub fn dominated_root_store(&self, key: FactKey) -> Option<RootStore> {
        let key = match key {
            FactKey::Field { atom, .. } => FactKey::AnyField(atom),
            other => other,
        };
        self.root_stores.get(&key).copied()
    }
}

/// The frozen keys of `flows` in `world`: each key that has one root store (`RootStore`) and no other write.
pub(super) fn root_stores(program: &crate::bytecode::ResidualProgram, world: World, flows: &[FunctionFlow], facts: &AotFacts,
    census: &Census, escaped: &Escapes,
) -> BTreeMap<FactKey, RootStore> {
    if world != World::Closed || flows.is_empty() { return BTreeMap::new(); }
    let order = RootOrder::of(program, flows, census, escaped);
    let root = program.function(order.body as usize);
    let (writes, reads) = fact_sites(flows);
    let mut roots = BTreeMap::new();
    for (&key, sites) in &writes {
        if wild(census, key) { continue; }
        let key_reads = reads.get(&key).map_or(&[][..], Vec::as_slice);
        let Some((pc, word)) = dominating_store(&order, flows, facts, census, sites, key_reads) else { continue };
        let Some(value) = store_value(program, root, &order.blocks, &order.dominators, pc) else { continue };
        // The solve's cell of the stored word is no wider than the constant it holds.
        if !word.cell.ty.is_subtype(Type::immediate(value)) { continue; }
        roots.insert(key, RootStore { function: order.body, pc, cell: word.cell, value });
    }
    roots
}

/// The frozen groups of `flows` (`FactKey::Global`, `FactKey::Slot`, and a named property's `FactKey::AnyField`) that hold a closure,
/// and the bodies those closures are, where no root store dominates every read of the group. Such a key is read before its closure
/// is stored, when it holds `undefined`, so its closure identity is no proof (`identity::proven`) and `census::single` resolves none
/// of it. A named property's group is the name-wide one (`fact_group`): a read of the name off any object is a read of the group.
/// Computed over the first pass of the solve, whose census names the closures a register call may reach (`reached_by`).
pub(super) fn undominated_closures(program: &crate::bytecode::ResidualProgram, flows: &[FunctionFlow], facts: &AotFacts, census: &Census,
    escaped: &Escapes,
) -> (BTreeSet<FactKey>, BTreeSet<u32>) {
    let order = RootOrder::of(program, flows, census, escaped);
    let (writes, reads) = fact_sites(flows);
    let mut keys = BTreeSet::new();
    let mut bodies = BTreeSet::new();
    for (&key, sites) in &writes {
        let closures: Vec<u32> = sites.iter().filter_map(|(_, _, word)| word.cell.ty.body_index()).collect();
        if closures.is_empty() { continue; }
        let key_reads = reads.get(&key).map_or(&[][..], Vec::as_slice);
        if wild(census, key) || (!prologue_store(program, key, sites) && dominating_store(&order, flows, facts, census, sites, key_reads).is_none()) {
            keys.insert(key);
            bodies.extend(closures);
        }
    }
    (keys, bodies)
}

/// Whether the one write of slot `key` is a hoisted declaration of its owner: made in the owner's prologue, which only makes
/// closures and stores them into the owner's slots, so it runs on entry before any code that could read a slot (a load, a
/// call, an access that may run a getter). Each activation of the owner makes its own slots, and every function that reads
/// one runs only after a call, which the prologue makes none of: no read sees the slot before its store, however often the
/// owner runs and whatever escapes (`dominating_store` asks only the body that runs once).
fn prologue_store(program: &crate::bytecode::ResidualProgram, key: FactKey, sites: &[(u32, u32, Word)]) -> bool {
    use crate::bytecode::Op;
    let [(function, pc, _)] = sites else { return false };
    match key {
        FactKey::Slot { owner, .. } if *function == owner => program.with_record(owner as usize, |body| {
            (*pc as usize) < body.code.len()
                && body.instruction_at(*pc as usize).op() == Op::StoreEnvLocal
                && (0..*pc as usize).all(|at| matches!(body.instruction_at(at).op(), Op::MakeClosure | Op::StoreEnvLocal))
        }),
        // A script's function declarations are hoisted: the root stores every one before its first read
        // or call, so a read in any function that runs after the root starts sees the store.
        FactKey::Global(_) if *function == 0 => program.with_record(0, |body| {
            (*pc as usize) < body.code.len()
                && matches!(body.instruction_at(*pc as usize).op(), Op::StoreName)
                && (0..*pc as usize).all(|at| matches!(body.instruction_at(at).op(),
                    Op::MakeClosure | Op::StoreName | Op::StoreEnvLocal))
        }),
        _ => false,
    }
}

/// The writes and the reads of each frozen key group of `flows`, by key group (`fact_group`), in flow order.
fn fact_sites(flows: &[FunctionFlow]) -> (BTreeMap<FactKey, Vec<(u32, u32, Word)>>, BTreeMap<FactKey, Vec<(u32, u32)>>) {
    let mut writes: BTreeMap<FactKey, Vec<(u32, u32, Word)>> = BTreeMap::new();
    let mut reads: BTreeMap<FactKey, Vec<(u32, u32)>> = BTreeMap::new();
    for (function, flow) in flows.iter().enumerate() {
        // One instruction that writes or reads several keys of a group (a named store writes the name's `Member` key and the
        // class's own or `MemberAny` key) is one site of it.
        for &(pc, key, word) in &flow.writes {
            let Some(group) = fact_group(key) else { continue };
            let sites = writes.entry(group).or_default();
            if !sites.iter().any(|&(at, site, _)| (at, site) == (function as u32, pc)) { sites.push((function as u32, pc, word)); }
        }
        for &(pc, key) in &flow.key_reads {
            let Some(group) = fact_group(key) else { continue };
            let sites = reads.entry(group).or_default();
            if !sites.contains(&(function as u32, pc)) { sites.push((function as u32, pc)); }
        }
    }
    (writes, reads)
}

/// The order facts of the body that runs the top-level code once (`body`: the root, or the CommonJS wrapper's body,
/// `identity::once_body`) the dominance rules read: its blocks and their dominators, and the functions a seed or an escape may
/// start at any time (`seeded`).
struct RootOrder {
    body: u32,
    blocks: Blocks,
    dominators: Dominators,
    seeded: Vec<bool>,
    /// Per function, whether it is a seed only as a closure a named property holds (`gate::named_closures`): code the call graph
    /// does not record may call it only once its closure exists, so only after its creation.
    named: Vec<bool>,
    /// Per function, the PC in the body of its closure's one creation site in the program, where it has one there.
    created: Vec<Option<u32>>,
}

impl RootOrder {
    fn of(program: &crate::bytecode::ResidualProgram, flows: &[FunctionFlow], census: &Census, escaped: &Escapes) -> Self {
        let body = super::identity::once_body(program);
        let root = program.function(body as usize);
        let blocks = Blocks::of(&Successors::of_code(root), root.code.len());
        let dominators = Dominators::of(&blocks, root.code.len());
        let mut seeded = vec![false; flows.len()];
        for seed in gate::started_seeds(program, flows, census, escaped) {
            if let Some(slot) = seeded.get_mut(seed as usize) { *slot = true; }
        }
        // The body runs once, from its entry, and its own reads are ordered by its dominators: no seed or escape starts it again
        // (`once_body`), though the host's call of the wrapper makes it a seed and its return an escape.
        if let Some(slot) = seeded.get_mut(body as usize) { *slot = false; }
        let mut named = vec![false; flows.len()];
        for function in gate::named_closures(flows) {
            if let Some(slot) = named.get_mut(function as usize) { *slot = !seeded[function as usize]; }
        }
        // Each body's creation sites: one in the body that runs once is the closure's only creation.
        let mut sites: Vec<Vec<(u32, u32)>> = vec![Vec::new(); flows.len()];
        for id in 0..program.function_count() {
            program.with_record(id, |function| for pc in 0..function.code.len() {
                let instruction = function.instruction_at(pc);
                if instruction.op() == crate::bytecode::Op::MakeClosure && let Some(made) = sites.get_mut(instruction.closure_function_index() as usize) {
                    made.push((id as u32, pc as u32));
                }
            });
        }
        let created = sites.iter().map(|made| match made.as_slice() { [(owner, pc)] if *owner == body => Some(*pc), _ => None }).collect();
        Self { body, blocks, dominators, seeded, named, created }
    }
}

/// The one write of a key that is a root store dominating every read of it (`key_reads`): the write is the key's only one, in the
/// body that runs once (`RootOrder::body`) and reached from its entry, and runs before every read. Its PC and the word it writes; None where any of that fails.
/// Shared by the immediate stores (`root_stores`) and the closure stores (`undominated_closures`).
fn dominating_store(order: &RootOrder, flows: &[FunctionFlow], facts: &AotFacts, census: &Census, sites: &[(u32, u32, Word)],
    key_reads: &[(u32, u32)],
) -> Option<(u32, Word)> {
    let [(function, pc, word)] = sites else { return None };
    // A store no path from the entry reaches never writes the key.
    if *function != order.body || !order.dominators.reached(*pc) { return None; }
    dominates_reads(flows, facts, census, order, *pc, key_reads).then_some((*pc, *word))
}

/// The key a write or a read of `key` belongs to: a global's own, a slot's own, and a named property's name-wide group (every
/// class's and every object's property of the name, `FactKey::AnyField`). A return or an element is in no frozen group.
fn fact_group(key: Key) -> Option<FactKey> {
    match key {
        Key::Global(atom) => Some(FactKey::Global(atom)),
        Key::Slot { owner, slot } => Some(FactKey::Slot { owner, slot }),
        Key::Member(atom) | Key::MemberAny(atom) | Key::MemberOn { atom, .. } => Some(FactKey::AnyField(atom)),
        Key::Return(_) | Key::Element(_) => None,
    }
}

/// Whether a write the analysis cannot follow reaches `key` (`Census::wild`, by the key's own kind).
fn wild(census: &Census, key: FactKey) -> bool {
    match key {
        FactKey::Global(atom) => census.wild(Key::Global(atom)),
        FactKey::Slot { owner, slot } => census.wild(Key::Slot { owner, slot }),
        FactKey::AnyField(atom) => census.wild(Key::Member(atom)),
        _ => true,
    }
}

/// The immediate a root store of `pc` writes: the constant its source register loads earlier in the same basic block, with
/// no write of that register in between. None where the block does not load one.
fn store_value(program: &crate::bytecode::ResidualProgram, root: &crate::bytecode::Function, blocks: &Blocks, dominators: &Dominators,
    pc: u32,
) -> Option<Value> {
    let pc = pc as usize;
    let source = root.instruction_at(pc).register_a();
    let block = dominators.block_of.get(pc).copied()?;
    let start = blocks.ranges.get(block)?.start;
    for at in (start..pc).rev() {
        let instruction = root.instruction_at(at);
        if !instruction.written_registers().any(|written| written == source) { continue; }
        let (destination, constant) = Operation::<(), ()>::decode_constant_load(instruction)?;
        if destination != source { return None; }
        return immediate(program.constants.get(constant)?);
    }
    None
}

/// The value a constant denotes where it is an immediate (no heap allocation): numbers, booleans, `null` and `undefined`.
fn immediate(constant: &Constant) -> Option<Value> {
    match constant {
        Constant::Number(number) => Some(Value::number(*number)),
        Constant::Boolean(value) => Some(Value::boolean(*value)),
        Constant::Null => Some(Value::NULL),
        Constant::Undefined => Some(Value::UNDEFINED),
        _ => None,
    }
}

/// Whether every read in `key_reads` runs after the store at root `store`: a read in the root is dominated by it, and a read in
/// another function runs only after it (`late`).
fn dominates_reads(flows: &[FunctionFlow], facts: &AotFacts, census: &Census, order: &RootOrder, store: u32, key_reads: &[(u32, u32)]) -> bool {
    if key_reads.is_empty() { return true; }
    let late = late_functions(flows, facts, census, order, store);
    key_reads.iter().all(|&(function, pc)| {
        if function == order.body { order.dominators.dominates_pc(store, pc) } else { late.get(function as usize).copied().unwrap_or(false) }
    })
}

/// Per function, whether it runs only after the store at `store` of the body that runs once (`RootOrder::body`): not a seed, and
/// every call the solve may reach it by is made in that body after the store, or from a function that is itself late. A closure
/// a named property holds (`RootOrder::named`) is late too where its one creation comes after the store, or where no point that
/// may run guest code (`FunctionFlow::guest_runs`, where code the call graph does not record may call it) comes before the
/// store: in the body before it, or in a function that is not late. A greatest fixpoint: a function starts late and loses the
/// mark at the first call that may run before the store. The root, where it is not the body, runs before it.
fn late_functions(flows: &[FunctionFlow], facts: &AotFacts, census: &Census, order: &RootOrder, store: u32) -> Vec<bool> {
    let (body, dominators) = (order.body as usize, &order.dominators);
    let after_store = |caller: usize, pc: u32, late: &[bool]| if caller == body { dominators.dominates_pc(store, pc) } else { late[caller] };
    let created_after = |function: usize| order.created[function].is_some_and(|pc| dominators.dominates_pc(store, pc));
    let mut late: Vec<bool> = (0..flows.len()).map(|function| function != body && function != 0 && !order.seeded[function]).collect();
    loop {
        let mut changed = false;
        let mut unmark = |callee: usize, late: &mut Vec<bool>| if let Some(mark) = late.get_mut(callee) && *mark { *mark = false; changed = true; };
        for (caller, flow) in flows.iter().enumerate() {
            for call in &flow.calls {
                if after_store(caller, call.pc, &late) { continue; }
                for callee in reached_by(caller as u32, call, facts, census) { unmark(callee as usize, &mut late); }
            }
            // Code the call graph does not record may call a named closure that exists at a guest run before the store: in the
            // body, one whose creation the run does not dominate; elsewhere, one not created after the store.
            let early: Vec<u32> = flow.guest_runs.iter().copied().filter(|&pc| !after_store(caller, pc, &late)).collect();
            for pc in early {
                for function in 0..flows.len() {
                    let exists = if caller == body { order.created[function].is_none_or(|made| !dominators.dominates_pc(pc, made)) } else { !created_after(function) };
                    if order.named[function] && exists { unmark(function, &mut late); }
                }
            }
        }
        if !changed { return late; }
    }
}

/// The functions a call may reach: `types::targets`, and for a register call the one closure its callee names where the solve names
/// none. A call the first pass resolves only through the census (`Census::target`) keeps its callee in the call graph this way.
fn reached_by(caller: u32, call: &super::flow::Call, facts: &AotFacts, census: &Census) -> Vec<u32> {
    let mut callees = targets(caller, call, facts, census);
    if callees.is_empty() && call.target == Target::Register && let Some(function) = census.target(call.callee) {
        callees.push(function);
    }
    callees
}

/// The immediate dominators of a function's basic blocks, from its entry block (block 0), over the blocks the entry reaches.
struct Dominators {
    /// The block each PC lies in.
    block_of: Vec<usize>,
    /// Per block, its immediate dominator (the entry's is itself); None where no path from the entry reaches the block.
    idom: Vec<Option<usize>>,
}

impl Dominators {
    /// The dominators of `blocks`, a function of `len` instructions (Cooper, Harvey and Kennedy's iteration over the reverse
    /// postorder of the reached blocks).
    fn of(blocks: &Blocks, len: usize) -> Self {
        let count = blocks.ranges.len();
        let mut block_of = vec![0; len];
        for (block, range) in blocks.ranges.iter().enumerate() { block_of[range.clone()].fill(block); }
        if count == 0 { return Self { block_of, idom: Vec::new() }; }
        let rpo = reverse_postorder(blocks);
        let mut order = vec![usize::MAX; count];
        for (index, &block) in rpo.iter().enumerate() { order[block] = index; }
        let mut predecessors: Vec<Vec<usize>> = vec![Vec::new(); count];
        for &block in &rpo {
            for &target in &blocks.targets[block] { predecessors[target].push(block); }
        }
        let mut idom: Vec<Option<usize>> = vec![None; count];
        idom[0] = Some(0);
        let mut changed = true;
        while changed {
            changed = false;
            for &block in rpo.iter().skip(1) {
                let found = predecessors[block].iter().filter(|&&pred| idom[pred].is_some()).fold(None, |found, &pred| {
                    Some(found.map_or(pred, |current| intersect(&idom, &order, pred, current)))
                });
                if found.is_some() && idom[block] != found {
                    idom[block] = found;
                    changed = true;
                }
            }
        }
        Self { block_of, idom }
    }

    /// Whether block `above` dominates block `below`: every path from the entry to `below` passes through `above`.
    fn dominates(&self, above: usize, below: usize) -> bool {
        let mut current = below;
        loop {
            if current == above { return true; }
            match self.idom.get(current).copied().flatten() {
                Some(up) if up != current => current = up,
                _ => return false,
            }
        }
    }

    /// Whether the instruction at `store` runs before the one at `pc` on every path to `pc` (strictly before). A `pc` no path
    /// from the entry reaches never runs, so it is ordered after any store.
    fn dominates_pc(&self, store: u32, pc: u32) -> bool {
        let (Some(&store_block), Some(&block)) = (self.block_of.get(store as usize), self.block_of.get(pc as usize)) else { return false };
        match self.idom.get(block).copied().flatten() {
            None => true,
            Some(_) if store_block == block => store < pc,
            Some(_) => self.dominates(store_block, block),
        }
    }

    /// Whether a path from the entry reaches the instruction at `pc`.
    fn reached(&self, pc: u32) -> bool {
        self.block_of.get(pc as usize).is_some_and(|&block| self.idom.get(block).copied().flatten().is_some())
    }
}

/// The blocks the entry reaches, in reverse postorder of a depth-first walk from the entry (which comes first).
fn reverse_postorder(blocks: &Blocks) -> Vec<usize> {
    let mut visited = vec![false; blocks.ranges.len()];
    let mut postorder = Vec::with_capacity(blocks.ranges.len());
    let mut stack = vec![(0_usize, 0_usize)];
    visited[0] = true;
    while let Some((block, next)) = stack.pop() {
        match blocks.targets[block].get(next).copied() {
            Some(target) => {
                stack.push((block, next + 1));
                if !visited[target] {
                    visited[target] = true;
                    stack.push((target, 0));
                }
            }
            None => postorder.push(block),
        }
    }
    postorder.reverse();
    postorder
}

/// The nearest common dominator of two reached blocks, by their reverse-postorder numbers.
fn intersect(idom: &[Option<usize>], order: &[usize], mut first: usize, mut second: usize) -> usize {
    while first != second {
        while order[first] > order[second] { first = idom[first].unwrap_or(0); }
        while order[second] > order[first] { second = idom[second].unwrap_or(0); }
    }
    first
}
