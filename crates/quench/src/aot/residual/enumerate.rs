//! A `for-in` over an object literal's class unrolls into a copy of its body per key: static control unfolds
//! (Futamura/Ershov), as a counted loop does (`unroll`). The solve proves the object's class at the loop's
//! `ForInStart` (`request`): an object literal whose fields are its literal's keys alone, none an array index, with
//! `Object.prototype` holding no field the program stored. Its keys are then the literal's, in order, and each copy
//! loads its key first, so a keyed read of the object (`GetEnumerated`) and a keyed store (`SetIndex`) by it are the
//! named field read and store of that key. The body must be straight-line code of copies, constants and those reads
//! and stores, so nothing it runs can delete a key or add one. The solve that follows proves the class keeps those
//! keys (`kept`): a store that adds a field elsewhere declines the program.
use super::bodies::{ProgramPc, retargeted};
use super::kinds::{Context, Val};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::unfold::{constant_load, named_read, named_store};
use quench_runtime::bytecode::{
    Register, ResidualProgram, WideInstruction, for_each_instruction_successor,
};
use quench_runtime::staged::meaning::performed;
use quench_runtime::staged::meaning_facts::{
    copied_register, defined_field, enumerated_read_registers, jump_destination,
};
use quench_runtime::staged::meaning_residual::{
    is_for_in_next_opcode, is_for_in_start_opcode, is_get_enumerated_opcode,
    is_load_const_opcode, is_make_object_opcode, is_move_opcode, is_set_index_opcode,
    makes_call, reads_register,
};
use std::cell::RefCell;

/// A `for-in` the solve proved enumerates the keys of one literal's class: the function and pc of its `ForInStart`,
/// the program site the unrolled block keeps of it and the register of its object, the class, and the keys in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Enumeration {
    pub(super) function: u32,
    pub(super) pc: u32,
    pub(super) site: ProgramPc,
    pub(super) object: Register,
    pub(super) class: u32,
    pub(super) atoms: Vec<u32>,
}

thread_local! {
    /// The enumerations a solve proved since the driver last took them (`take`).
    static REQUESTED: RefCell<Vec<Enumeration>> = const { RefCell::new(Vec::new()) };
}

/// The enumerations solves proved since the last take.
pub(super) fn take() -> Vec<Enumeration> {
    REQUESTED.with(|requested| std::mem::take(&mut *requested.borrow_mut()))
}

/// A `ForInStart` the solve reaches, which declines: where its object is a literal whose keys it proves, the
/// enumeration is noted for the driver to unroll (`take`).
pub(super) fn request(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    source: Register,
) -> Result<Val, String> {
    let object = super::kinds::register(state, source)?;
    if let Some(enumeration) = enumeration(cx, pc, &object, source) {
        REQUESTED.with(|requested| requested.borrow_mut().push(enumeration));
    }
    Err(format!("a for-in over {object:?}"))
}

/// The enumeration of a `for-in` at `pc` over `object`: an object of a literal's class that holds the literal's
/// keys alone, none an array index, beside an `Object.prototype` the program stored nothing on.
fn enumeration(
    cx: &Context<'_>,
    pc: usize,
    object: &Val,
    register: Register,
) -> Option<Enumeration> {
    let Val::Object(class) = object else {
        return None;
    };
    let (function, at) = cx.bodies.literal_site(*class)?;
    let atoms = literal_keys(cx, cx.bodies.code(function), at as usize)?;
    let indexed = atoms
        .iter()
        .any(|atom| cx.program.atoms.get(*atom as usize).is_none_or(is_index));
    let prototype = cx
        .facts
        .methods
        .get(cx.facts.object_prototype() as usize)
        .is_some_and(|methods| !methods.is_empty());
    let within = cx
        .facts
        .classes
        .get(*class as usize)
        .is_some_and(|fields| fields.iter().all(|(atom, _)| atoms.contains(atom)));
    (!indexed && !prototype && within).then(|| Enumeration {
        function: cx.function,
        pc: pc as u32,
        site: cx.bodies.sites(cx.function)[pc],
        object: register,
        class: *class,
        atoms,
    })
}

/// The keys, in order, of the object literal at `at` of `code`: its shape's (`{a: x}`), or the `DefineField`s of the
/// straight-line code that follows an empty one (`MakeObject`) up to its first other use of the object, a call or a
/// branch: until then nothing else holds the object, so nothing else defines a key of it. A key a later store adds
/// is the solve's to rule out (`kept`).
fn literal_keys(cx: &Context<'_>, code: &[WideInstruction], at: usize) -> Option<Vec<u32>> {
    let literal = *code.get(at)?;
    if let Some((site, _)) = super::heap::object_literal(literal) {
        return cx.program.object_site_atoms(site).map(<[u32]>::to_vec);
    }
    if !is_make_object_opcode(literal) {
        return None;
    }
    let object = literal.result_register();
    let mut atoms = Vec::new();
    for (pc, instruction) in code.iter().enumerate().skip(at + 1) {
        match *instruction {
            i if let Some(atom) = defined_key(i, object) => atoms.push(atom),
            i if apart(pc, i, object) => {}
            _ => break,
        }
    }
    Some(atoms)
}

/// The atom `instruction` defines on `object` from another register, where it is a field definition of `object`.
fn defined_key(instruction: WideInstruction, object: Register) -> Option<u32> {
    let (holder, value, atom) = defined_field(performed(instruction).as_ref())?;
    (holder == object && value != object).then_some(atom)
}

/// Whether `instruction` at `pc` runs on, with `object` held nowhere else: it falls through, calls nothing, and
/// neither reads nor writes the object's register.
fn apart(pc: usize, instruction: WideInstruction, object: Register) -> bool {
    let mut straight = true;
    for_each_instruction_successor(pc, instruction, |target| straight &= target == pc + 1);
    let held =
        reads_register(instruction, object) || instruction.written_registers().any(|r| r == object);
    straight && !held && !makes_call(instruction)
}

/// The enumerations a retry over more copies keeps (`kinds::analyze`): those whose `for-in` and literal are in
/// functions that keep their index (`Bodies::settled`). A literal's class counts past every function in the order of
/// its function, so such an enumeration's class moves by the functions added (`renumbered`). One in a closure a copy
/// makes, or over its literal, is proved again.
pub(super) fn carried(
    bodies: &super::bodies::Bodies,
    enumerations: &[Enumeration],
) -> Vec<Enumeration> {
    let own = |function: u32| (function as usize) < bodies.settled();
    enumerations
        .iter()
        .filter(|e| own(e.function) && bodies.literal_site(e.class).is_some_and(|(f, _)| own(f)))
        .cloned()
        .collect()
}

/// `carried` with each class counted past `to` functions rather than `from` (`bodies::Bodies::literal_class`).
pub(super) fn renumbered(carried: &mut [Enumeration], (from, to): (usize, usize)) {
    for enumeration in carried {
        enumeration.class = (enumeration.class as usize - from + to) as u32;
    }
}

/// Whether the solve over the unrolled bodies holds each `carried` enumeration's object an object of its class alone
/// where its block begins (the first instruction that keeps the `for-in`'s site): a copy's literal of the same keys,
/// or any other value, that reaches the `for-in` there makes the unroll unproven, and the retry proves it again.
pub(super) fn unrolled_as_proved(
    analysis: &super::kinds::Analysis,
    carried: &[Enumeration],
) -> bool {
    carried.iter().all(|e| {
        let at = analysis
            .bodies
            .sites(e.function)
            .iter()
            .position(|site| *site == e.site);
        let kinds = analysis
            .functions
            .get(e.function as usize)
            .and_then(Option::as_ref);
        at.and_then(|pc| kinds?.states.slot(pc, usize::from(e.object)))
            == Some(&Val::Object(e.class))
    })
}

/// Whether `class` holds the fields `atoms` alone (a store elsewhere adds none).
pub(super) fn kept(facts: &super::heap::Facts, class: u32, atoms: &[u32]) -> bool {
    facts.classes.get(class as usize).is_some_and(|fields| {
        fields.len() == atoms.len() && fields.iter().all(|(atom, _)| atoms.contains(atom))
    })
}

/// Whether `name` is an array index, which a `for-in` visits before the other keys, in numeric order.
fn is_index(name: &str) -> bool {
    name.parse::<u32>()
        .is_ok_and(|index| index != u32::MAX && index.to_string() == name)
}

type Code = (Vec<WideInstruction>, Vec<ProgramPc>);

/// `code` with each enumeration of `function` unrolled, the last first so the earlier pcs hold; `None` where none does.
pub(super) fn enumerated(
    program: &mut ResidualProgram,
    (code, sites): (&[WideInstruction], &[ProgramPc]),
    function: u32,
    enumerations: &[Enumeration],
) -> Option<Code> {
    let mut mine: Vec<&Enumeration> = enumerations
        .iter()
        .filter(|e| e.function == function)
        .collect();
    mine.sort_by_key(|e| std::cmp::Reverse(e.pc));
    let mut current: Code = (code.to_vec(), sites.to_vec());
    let mut any = false;
    for enumeration in mine {
        if let Some(next) = unrolled(program, &current, enumeration) {
            current = next;
            any = true;
        }
    }
    any.then_some(current)
}

/// The loop `start: ForInStart; head: ForInNext → exit; body; latch: Jump head; exit:` of `enumeration` as its copies.
fn unrolled(
    program: &mut ResidualProgram,
    (code, sites): &Code,
    enumeration: &Enumeration,
) -> Option<Code> {
    let start = enumeration.pc as usize;
    let (head, latch) = shape(code, start)?;
    let next = code[head];
    let object = code[start].register_b();
    let mut block = vec![(
        constant_load(code[start].result_register(), program.undefined_constant()?),
        sites[start],
    )];
    for atom in &enumeration.atoms {
        let name = program.atoms.get(*atom as usize)?.to_string();
        block.push((
            constant_load(next.result_register(), program.string_constant(&name)?),
            sites[head],
        ));
        block.extend(
            copy(
                &code[head + 1..latch],
                next.result_register(),
                (object, *atom),
            )?
            .into_iter()
            .zip(sites[head + 1..latch].iter().copied()),
        );
    }
    Some(splice((code, sites), block, (start, latch)))
}

/// The head and latch of the loop whose `ForInStart` is at `start`: its `ForInNext` follows, exits past the latch,
/// and the latch jumps back to it; no jump leaves the body or enters it but the latch's.
fn shape(code: &[WideInstruction], start: usize) -> Option<(usize, usize)> {
    let head = start + 1;
    let (begin, next) = (*code.get(start)?, *code.get(head)?);
    if !is_for_in_start_opcode(begin) || !is_for_in_next_opcode(next) {
        return None;
    }
    let latch = usize::try_from(next.jump_target()).ok()?.checked_sub(1)?;
    let back = code
        .get(latch)
        .is_some_and(|jump| jump_destination(*jump) == Some(head));
    let mut entered = true;
    for (pc, instruction) in code
        .iter()
        .enumerate()
        .filter(|(pc, _)| !(start..=latch).contains(pc))
    {
        for_each_instruction_successor(pc, *instruction, |target| {
            entered &= !(head..=latch).contains(&target)
        });
    }
    let object = begin.register_b();
    let kept = code[head + 1..latch]
        .iter()
        .all(|instruction| instruction.written_registers().all(|r| r != object));
    (back && entered && kept && latch > head).then_some((head, latch))
}

/// The body's copy for the key in `key` of `object`'s field `atom`: each keyed read of the object and keyed store by a
/// register holding the key is the named one; `None` where the body runs anything but copies, constants and those.
fn copy(
    body: &[WideInstruction],
    key: Register,
    (object, atom): (Register, u32),
) -> Option<Vec<WideInstruction>> {
    let mut holders = BitSet::new(usize::from(u16::MAX) + 1);
    holders.insert(usize::from(key));
    body.iter()
        .map(|instruction| {
            let copied = named(*instruction, &holders, (object, atom))?;
            hold(&mut holders, *instruction);
            Some(copied)
        })
        .collect()
}

/// `instruction` of a copy whose key registers are `holders`: a keyed read of `object` or a keyed store by the key as
/// the named one of `atom`, a copy or constant as it is; `None` for anything else.
fn named(
    instruction: WideInstruction,
    holders: &BitSet,
    (object, atom): (Register, u32),
) -> Option<WideInstruction> {
    let keyed = |register: Register| holders.contains(usize::from(register));
    Some(match instruction {
        i if let Some(destination) = keyed_read_destination(i, object, holders) => {
            named_read(destination, object, atom)
        }
        i if is_set_index_opcode(i) && keyed(i.register_c()) => {
            named_store(i.register_a(), i.register_b(), atom)
        }
        i if is_move_opcode(i) || is_load_const_opcode(i) => i,
        _ => return None,
    })
}

/// The result register of `instruction` where it reads `object` (`GetEnumerated`) by a key `holders` holds.
fn keyed_read_destination(
    instruction: WideInstruction,
    object: Register,
    holders: &BitSet,
) -> Option<Register> {
    let (destination, base, key) = enumerated_read_registers(performed(instruction).as_ref())?;
    (base == object && holders.contains(usize::from(key))).then_some(destination)
}

/// The key registers past `instruction`: a copy of one holds the key, any other register it defines does not.
fn hold(holders: &mut BitSet, instruction: WideInstruction) {
    if !(is_move_opcode(instruction)
        || is_load_const_opcode(instruction)
        || is_get_enumerated_opcode(instruction))
    {
        return;
    }
    let defined = usize::from(instruction.result_register());
    if copied_register(performed(instruction).as_ref())
        .is_some_and(|source| holders.contains(usize::from(source)))
    {
        holders.insert(defined);
    } else {
        holders.remove(defined);
    }
}

/// `code` with `start..=latch` replaced by `block` and the jumps past it moved.
fn splice(
    (code, sites): (&[WideInstruction], &[ProgramPc]),
    block: Vec<(WideInstruction, ProgramPc)>,
    (start, latch): (usize, usize),
) -> Code {
    let moved = |target: u32| match target as usize {
        target if target <= start => target as u32,
        target => (target + block.len() - (latch - start + 1)) as u32,
    };
    let before = code[..start]
        .iter()
        .zip(sites)
        .map(|(i, s)| (retargeted(*i, &moved), *s));
    let after = code[latch + 1..]
        .iter()
        .zip(&sites[latch + 1..])
        .map(|(i, s)| (retargeted(*i, &moved), *s));
    before.chain(block.iter().copied()).chain(after).unzip()
}
