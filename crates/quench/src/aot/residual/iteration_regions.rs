//! Loops whose iterations own the objects they allocate (`mark_iterations`): in a function that owns its objects
//! (`regions::mark_regions`), an innermost loop none of whose objects outlives its iteration rewinds the region arena to
//! the top it had on entering the loop, at each back edge (`replay_support::arena::quench_region_rewind`). Memory is
//! then one iteration's objects, not every iteration's until the return.
//!
//! An object of an iteration outlives it only through a register or local the next iteration (or the code after the
//! loop, which the head's exit reaches) reads, or through a store into an object made before the iteration. So a loop
//! qualifies where every frame slot that holds an object and is live at its head is written nowhere in it, and nothing
//! it runs stores an object into the heap: a callee only into the object its construction made (`Stores`).
use super::bodies::Bodies;
use super::heap::written_object;
use super::kinds::{FunctionKinds, Val};
use super::loop_access::innermost_loops;
use super::regions::holds_object;
use quench_runtime::ResidualProgram;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{
    ControlFlowLayout, InstructionField, Register, Traits, WideInstruction,
};
use quench_runtime::compile::liveness::{RegisterSet, register_in, transfer};

/// Where a function stores objects into the heap: into objects other than its `this`, and into its `this`.
#[derive(Clone, Copy, Default, PartialEq)]
struct Stores {
    beyond_this: bool,
    to_this: bool,
}

impl Stores {
    /// What a function the analysis did not solve may store.
    const ANY: Self = Self {
        beyond_this: true,
        to_this: true,
    };
}

/// A call's effect on the stores of its caller: a plain call, a construction (whose `this` is the object it makes),
/// or a callee the build cannot name, which may store an object it is passed.
enum Callee {
    Plain(u32),
    Construct(u32),
    Unknown,
}

/// Whether `instruction` is a store into the heap: a row whose effect class writes a record (a field, an element, a
/// capture or an environment local), other than one that makes the record it writes.
fn heap_store(instruction: WideInstruction) -> bool {
    instruction.op().writes_heap() && !instruction.op().traits().has(Traits::ALLOCATES)
}

/// The record a heap store writes, as the store's layout names it.
#[derive(Clone, Copy)]
enum Target {
    /// A field store with no receiver register writes `this`.
    This,
    /// A field or element store writes the object in its register.
    Register(Register),
    /// A capture, binding or global store writes a record no frame slot names.
    Elsewhere,
}

impl Target {
    fn of(instruction: WideInstruction) -> Self {
        let op = instruction.op();
        if op.field_store().is_some() {
            return written_object(instruction).map_or(Self::This, Self::Register);
        }
        match op.field_layout(InstructionField::B).is_register_field() {
            true => Self::Register(instruction.register_b()),
            false => Self::Elsewhere,
        }
    }

    /// The slot that holds the written record rather than a stored value.
    fn slot(self) -> Option<Register> {
        match self {
            Self::Register(register) => Some(register),
            Self::This | Self::Elsewhere => None,
        }
    }
}

/// Whether `instruction` makes a record its caller's region keeps: an allocation or a construction (`Traits::ALLOCATES`).
fn makes_record(instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::ALLOCATES)
}

/// Whether `instruction` is a construction, whose `this` is the record it makes.
fn constructs(instruction: WideInstruction) -> bool {
    instruction.op().traits().has(Traits::CONSTRUCTION)
}

/// Whether `instruction` reads an object from a frame slot other than `skip`: a register its liveness uses
/// (`liveness::transfer`, a call's window whole), or a local where it loads one.
fn reads_object(
    (program, registers): (&ResidualProgram, usize),
    instruction: WideInstruction,
    state: &[Val],
    skip: Option<Register>,
) -> bool {
    let (uses, _) = transfer(
        instruction,
        program,
        &program.field_sites,
        &program.superinstructions,
    );
    let loads_local = instruction.op().traits().has(Traits::FRAME_LOCAL_LOAD);
    state.iter().enumerate().any(|(slot, kind)| {
        holds_object(kind)
            && skip.is_none_or(|skip| usize::from(skip) != slot)
            && match slot < registers {
                true => slot >= RegisterSet::BITS as usize || register_in(uses, slot),
                false => loads_local,
            }
    })
}

impl Callee {
    /// Whether a call of it leaves every object where it was, by the callees' `stores`: a plain callee stores none, a
    /// construction none but into the object it makes. A callee the build cannot name may store what it is passed.
    fn keeps(&self, stores: &[Stores], passes_object: impl FnOnce() -> bool) -> bool {
        let stored = |function: &u32| {
            stores
                .get(*function as usize)
                .copied()
                .unwrap_or(Stores::ANY)
        };
        match self {
            Self::Plain(function) => stored(function) == Stores::default(),
            Self::Construct(function) => !stored(function).beyond_this,
            Self::Unknown => !passes_object(),
        }
    }
}

/// The callee of the call `instruction` at `pc` of `caller`, by its callee register's kind.
fn callee(
    bodies: &Bodies,
    (caller, pc): (u32, usize),
    instruction: WideInstruction,
    state: &[Val],
) -> Callee {
    match state.get(usize::from(instruction.register_b())) {
        Some(Val::Closure(function)) if constructs(instruction) => {
            Callee::Construct(bodies.callee(caller, pc, *function))
        }
        Some(Val::Closure(function) | Val::Bound(function)) => {
            Callee::Plain(bodies.callee(caller, pc, *function))
        }
        _ => Callee::Unknown,
    }
}

/// A function's own stores, and the calls whose callees' stores it takes on.
fn own_stores(
    program: &ResidualProgram,
    bodies: &Bodies,
    index: u32,
    kinds: &FunctionKinds,
) -> (Stores, Vec<Callee>) {
    let frame = (program, bodies.registers(index));
    let (mut own, mut calls) = (Stores::default(), Vec::new());
    for (pc, instruction) in bodies.code(index).iter().copied().enumerate() {
        let Some(state) = kinds.states.get(pc) else {
            continue;
        };
        if instruction.op().control_flow_layout() == ControlFlowLayout::Call {
            match callee(bodies, (index, pc), instruction, &state) {
                Callee::Unknown
                    if reads_object(frame, instruction, &state, Some(instruction.register_b())) =>
                {
                    own.beyond_this = true;
                }
                Callee::Unknown => {}
                known => calls.push(known),
            }
            continue;
        }
        if !heap_store(instruction) {
            continue;
        }
        let target = Target::of(instruction);
        if reads_object(frame, instruction, &state, target.slot()) {
            match target {
                Target::This => own.to_this = true,
                Target::Register(_) | Target::Elsewhere => own.beyond_this = true,
            }
        }
    }
    (own, calls)
}

/// Each function's stores, its callees' taken on: a callee that does not keep its caller's objects where they were
/// (`Callee::keeps`) may store one beyond its caller's `this`.
fn all_stores(
    program: &ResidualProgram,
    bodies: &Bodies,
    functions: &[Option<FunctionKinds>],
) -> Vec<Stores> {
    let local: Vec<(Stores, Vec<Callee>)> = functions
        .iter()
        .enumerate()
        .map(|(index, kinds)| match kinds {
            Some(kinds) => own_stores(program, bodies, index as u32, kinds),
            None => (Stores::ANY, Vec::new()),
        })
        .collect();
    let mut stores: Vec<Stores> = local.iter().map(|(own, _)| *own).collect();
    loop {
        let next: Vec<Stores> = local
            .iter()
            .zip(&stores)
            .map(|((_, calls), now)| Stores {
                beyond_this: now.beyond_this
                    || calls.iter().any(|call| !call.keeps(&stores, || true)),
                to_this: now.to_this,
            })
            .collect();
        if next == stores {
            return stores;
        }
        stores = next;
    }
}

/// Whether every path from `pc` writes `slot` before reading it.
fn dead_at(program: &ResidualProgram, code: &[WideInstruction], pc: usize, slot: Register) -> bool {
    match pc.checked_sub(1) {
        Some(before) => super::split_fold::dead_after(program, code, before, slot),
        None => false,
    }
}

/// The frame slots an instruction of `span` writes, of the `slots` a state holds: every local where one stores a local.
fn written_slots(
    code: &[WideInstruction],
    (head, latch): (usize, usize),
    slots: usize,
    registers: usize,
) -> BitSet {
    let mut written = BitSet::new(slots);
    for instruction in &code[head..=latch] {
        for register in instruction.written_registers() {
            written.checked_insert(usize::from(register));
        }
        if instruction.op().traits().has(Traits::STORES_LOCAL_SLOT) {
            (registers..slots).for_each(|slot| _ = written.insert(slot));
        }
    }
    written
}

/// Whether the loop `head..=latch` of function `index` keeps every object of an iteration to it (module docs).
fn owns_iterations(
    (program, bodies, stores): (&ResidualProgram, &Bodies, &[Stores]),
    (index, kinds, registers): (u32, &FunctionKinds, usize),
    (head, latch): (usize, usize),
) -> bool {
    let code = bodies.code(index);
    let Some(at_head) = kinds.states.get(head) else {
        return false;
    };
    let written = written_slots(code, (head, latch), at_head.len(), registers);
    let live = |slot: usize| match Register::try_from(slot) {
        Ok(register) if slot < registers => !dead_at(program, code, head, register),
        _ => true,
    };
    let carried = at_head
        .iter()
        .enumerate()
        .any(|(slot, kind)| holds_object(kind) && written.contains(slot) && live(slot));
    let origin = program.function(bodies.origin(index));
    super::loop_access::enters_at_head(origin, code, (head, latch))
        && !carried
        && body_stores_nothing(program, bodies, (index, kinds, stores), (head, latch))
}

/// Whether nothing the loop runs stores an object into the heap, its constructions' stores into the objects they make
/// aside.
fn body_stores_nothing(
    program: &ResidualProgram,
    bodies: &Bodies,
    (index, kinds, stores): (u32, &FunctionKinds, &[Stores]),
    (head, latch): (usize, usize),
) -> bool {
    let code = bodies.code(index);
    let frame = (program, bodies.registers(index));
    (head..=latch).all(|pc| {
        let instruction = code[pc];
        let Some(state) = kinds.states.get(pc) else {
            return true;
        };
        if instruction.op().control_flow_layout() == ControlFlowLayout::Call {
            let passes_object =
                || reads_object(frame, instruction, &state, Some(instruction.register_b()));
            return callee(bodies, (index, pc), instruction, &state).keeps(stores, passes_object);
        }
        !(heap_store(instruction)
            && reads_object(frame, instruction, &state, Target::of(instruction).slot()))
    })
}

/// Marks each owning function's innermost loops whose iterations own their objects (module docs), and gives up the
/// region of an owning function a loop of which allocates where no such loop frees: its region would hold every
/// iteration's objects until the return, which the collector frees as they die. A function with handlers keeps no
/// loop: a throw leaves one by no edge the emitter rewinds on.
pub(super) fn mark_iterations(
    program: &ResidualProgram,
    bodies: &Bodies,
    functions: &mut [Option<FunctionKinds>],
) {
    let stores = all_stores(program, bodies, functions);
    loop {
        let net = net_allocating(bodies, functions);
        let mut demoted = false;
        for (index, kinds) in functions.iter_mut().enumerate() {
            let Some(kinds) = kinds.as_mut().filter(|kinds| kinds.regions.function) else {
                continue;
            };
            kinds.regions.iterations =
                owned_loops((program, bodies, &stores, &net), (index as u32, kinds));
            if grows_in_loop(bodies, &net, (index as u32, kinds)) {
                kinds.regions.function = false;
                kinds.regions.iterations.clear();
                demoted = true;
            }
        }
        if !demoted {
            return;
        }
    }
}

/// The innermost loops of owning function `index` that allocate and whose iterations own their objects: one that
/// allocates nothing has nothing to free at its back edge.
fn owned_loops(
    (program, bodies, stores, net): (&ResidualProgram, &Bodies, &[Stores], &BitSet),
    (index, kinds): (u32, &FunctionKinds),
) -> Vec<(usize, usize)> {
    if !program.function(bodies.origin(index)).handlers.is_empty() {
        return Vec::new();
    }
    let registers = bodies.registers(index);
    innermost_loops(bodies.code(index))
        .into_iter()
        .filter(|&(head, latch)| {
            (head..=latch).any(|pc| allocates(bodies, net, (index, kinds), pc))
        })
        .filter(|&span| owns_iterations((program, bodies, stores), (index, kinds, registers), span))
        .collect()
}

/// Whether the instruction at `pc` of `index` makes arena memory its caller's region keeps: a construction or a
/// literal, or a call of a function that does (`net`).
fn allocates(
    bodies: &Bodies,
    net: &BitSet,
    (index, kinds): (u32, &FunctionKinds),
    pc: usize,
) -> bool {
    let instruction = bodies.code(index)[pc];
    if makes_record(instruction) {
        return true;
    }
    if instruction.op().control_flow_layout() != ControlFlowLayout::Call {
        return false;
    }
    let Some(state) = kinds.states.get(pc) else {
        return false;
    };
    match callee(bodies, (index, pc), instruction, &state) {
        Callee::Plain(function) | Callee::Construct(function) => net.contains(function as usize),
        Callee::Unknown => false,
    }
}

/// Per function, whether a call of it leaves arena memory in its caller's region: it allocates and owns no region of
/// its own, which would free what it made at its return.
fn net_allocating(bodies: &Bodies, functions: &[Option<FunctionKinds>]) -> BitSet {
    let mut net = BitSet::new(functions.len());
    loop {
        let next = BitSet::from_fn(functions.len(), |index| {
            functions[index].as_ref().is_some_and(|kinds| {
                !kinds.regions.function
                    && (0..bodies.code(index as u32).len())
                        .any(|pc| allocates(bodies, &net, (index as u32, kinds), pc))
            })
        });
        if next == net {
            return net;
        }
        net = next;
    }
}

/// Whether a loop of owning function `index` allocates outside every loop whose iterations own their objects.
fn grows_in_loop(bodies: &Bodies, net: &BitSet, (index, kinds): (u32, &FunctionKinds)) -> bool {
    let owned = |pc: usize| {
        kinds
            .regions
            .iterations
            .iter()
            .any(|&(head, latch)| (head..=latch).contains(&pc))
    };
    super::loop_access::loops(bodies.code(index))
        .into_iter()
        .any(|(head, latch)| {
            (head..=latch).any(|pc| !owned(pc) && allocates(bodies, net, (index, kinds), pc))
        })
}
