//! What every register holds at every instruction of a residual program (`aot::residual`): a
//! numeric kind, a value the build knows whole (a closure, a text, a host object), or a
//! dynamic edge value (an argument's bytes). Solved forward per function, then across
//! functions until call sites and returns agree. An instruction outside the forms below
//! makes the program not residual, and the compile keeps its engine image.
use quench_runtime::bytecode::{Constant, Op, Operand, OperandKind, WideInstruction};
use quench_runtime::ResidualProgram;
use std::rc::Rc;

/// A register's value at one instruction, ordered by `join`.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Val {
    /// No path has defined it yet.
    Unset,
    Undefined,
    /// A Number that is an int32.
    Int32,
    /// An int32 a branch proved below another int32 (`i < n`), so a step up stays an int32.
    Bounded,
    Number,
    Text(Rc<str>),
    Closure(u32),
    Process,
    Console,
    Log,
    Argv,
    /// An element of `process.argv`: its bytes, or `undefined` past its end.
    Argument,
    /// A string built of texts and values captured where it was built.
    Concat(Rc<[Piece]>),
    Null,
    /// An object its class's constructor (a function index) built: a pointer to its fields.
    Object(u32),
    /// An object of the class, or `null`: a pointer that may be null.
    Ref(u32),
    /// A class's prototype (`C.prototype`), known whole: what its fields hold are the class's
    /// methods, Static facts of the closed program (`heap::Facts::methods`).
    Prototype(u32),
    /// A boolean, a comparison's result: a byte, 0 or 1.
    Boolean,
    /// An array literal built at (function, pc): a pointer to its fixed count of words
    /// (`heap::Facts::arrays`).
    Array(u32, u32),
    /// An int32 of at most this many magnitude bits (|x| <= 2^bits, under `INT32_BITS`): a sum,
    /// difference or product by a constant of narrower integers, which no overflow reaches (`ops::number`).
    Exact(u8),
    /// The int32 residue (modulo 2^32) of an integer of at most this many magnitude bits (at most
    /// `ops::EXACT_BITS`, so its binary64 is exact): an integer operation whose every use applies ToInt32
    /// (`aot_facts::truncated`), computed wrapping. No other instruction reads it.
    Wrapped(u8),
    /// An int32 a mask by a constant proves in `0..=k` (`x & k`): an index that reads an array
    /// literal of more than `k` elements needs no bounds test.
    Masked(u32),
    /// A non-null object of one of two or more classes (sorted): a pointer whose object's first
    /// word is its class (`union::tagged`).
    Union(Rc<[u32]>),
    /// Method `atom` read from a `Union`: the closure is the receiver's class's, which the call
    /// picks by the class word (`union::targets`).
    Method(u32),
    /// A host module namespace the entry imports (`node:readline/promises`).
    Module(Rc<str>),
    /// A function of a host module's namespace (`createInterface`).
    HostFunction(HostFunction),
    /// A host module's live object (a `readline` interface).
    Readline,
    /// A line the host read at a blocking question: runtime bytes, as an argument's are.
    Line,
    /// A readline interface's history: a non-terminal host keeps none.
    History,
    /// The standard input and output streams a host module is made over.
    Stdin,
    Stdout,
    /// A literal site's object: the object site a `MakeObjectLiteral`/`MakeObject2` builds whole,
    /// or the pc a `MakeObject` allocates at for the constant-key stores that follow. A read of
    /// its fields is refused, and a host call that takes it reads none, so a site nothing reads
    /// builds nothing (`emit`).
    Literal(u32),
    /// Paths disagree on what it is: reading it ends the residual program.
    Top,
}

/// A function a host module's namespace exports, as the analysis types it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HostFunction {
    ReadlineCreateInterface,
    ReadlineQuestion,
    ReadlineSetPrompt,
    ReadlinePrompt,
    ReadlineOn,
    ReadlineClose,
    ReadlineHistoryJoin,
    TextStartsWith,
}

/// A part of a `Concat`: a text, or the value operand `side` of the `+` at `pc` held there.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Piece {
    Text(Rc<str>),
    Value { pc: u32, side: u8, kind: Val },
}

/// The rank of an int32 kind: the narrowest numeric kind.
pub(super) const RANK_INT32: u8 = 0;
/// The magnitude bits of an int32: |x| <= 2^31.
pub(super) const INT32_BITS: u8 = 31;
/// The rank of a Number kind: the widest numeric kind, a binary64.
pub(super) const RANK_NUMBER: u8 = 2;
/// The rank a comparison of addresses compares at: past every numeric kind.
pub(super) const RANK_POINTER: u8 = 3;

/// The join of two int32-ranked kinds: a residue where either is one, an exact int32 of the wider
/// magnitude where both are narrow, else an int32.
fn integers(left: &Val, right: &Val) -> Val {
    let bits = left.magnitude().max(right.magnitude()).unwrap_or(INT32_BITS);
    match (left, right) {
        (Val::Wrapped(_), _) | (_, Val::Wrapped(_)) => Val::Wrapped(bits.max(INT32_BITS)),
        (Val::Exact(_) | Val::Masked(_), Val::Exact(_) | Val::Masked(_)) if bits < INT32_BITS => Val::Exact(bits),
        _ => Val::Int32,
    }
}

/// The join of two strings built of the same pieces: each value piece of the join of its kinds
/// (one `+` operand reached with a constant's kind on one path and a wider one on another).
fn concat(a: &[Piece], b: &[Piece]) -> Val {
    let joined: Option<Vec<Piece>> = a.iter().zip(b).map(|pair| match pair {
        (Piece::Text(x), Piece::Text(y)) if x == y => Some(Piece::Text(x.clone())),
        (Piece::Value { pc, side, kind: x }, Piece::Value { pc: other_pc, side: other_side, kind: y }) if pc == other_pc && side == other_side =>
            Some(Piece::Value { pc: *pc, side: *side, kind: x.join(y) }).filter(|piece| !matches!(piece, Piece::Value { kind: Val::Top, .. })),
        _ => None,
    }).collect();
    joined.map_or(Val::Top, |pieces| Val::Concat(pieces.into()))
}

impl Val {
    /// The numeric kinds, in widening order.
    pub(super) fn rank(&self) -> Option<u8> {
        match self {
            Self::Int32 | Self::Bounded | Self::Masked(_) | Self::Exact(_) | Self::Wrapped(_) => Some(RANK_INT32),
            Self::Number => Some(RANK_NUMBER),
            _ => None,
        }
    }

    pub(super) fn of_rank(rank: u8) -> Self {
        if rank == RANK_INT32 { Self::Int32 } else { Self::Number }
    }

    /// Whether the code holds it as a pointer: an object, or `null`.
    pub(super) fn is_pointer(&self) -> bool {
        matches!(self, Self::Null | Self::Object(_) | Self::Ref(_) | Self::Array(..) | Self::Union(_))
    }

    /// The class of an object kind.
    pub(super) fn class(&self) -> Option<u32> {
        match self {
            Self::Object(class) | Self::Ref(class) => Some(*class),
            _ => None,
        }
    }

    /// The magnitude bits of an integer kind: |x| <= 2^bits.
    pub(super) fn magnitude(&self) -> Option<u8> {
        match self {
            Self::Int32 | Self::Bounded => Some(INT32_BITS),
            Self::Masked(mask) => Some((u32::BITS - mask.leading_zeros()) as u8),
            Self::Exact(bits) | Self::Wrapped(bits) => Some(*bits),
            _ => None,
        }
    }

    /// The classes a non-null object kind may be of.
    pub(super) fn objects(&self) -> Option<&[u32]> {
        match self {
            Self::Object(class) => Some(std::slice::from_ref(class)),
            Self::Union(classes) => Some(classes),
            _ => None,
        }
    }

    pub(super) fn join(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Unset, value) | (value, Self::Unset) => value.clone(),
            (left, right) if left == right => left.clone(),
            (Self::Null, object) | (object, Self::Null) if object.class().is_some() => Self::Ref(object.class().unwrap_or_default()),
            (left, right) if left.class().is_some() && left.class() == right.class() => Self::Ref(left.class().unwrap_or_default()),
            (Self::Masked(a), Self::Masked(b)) => Self::Masked(*a.max(b)),
            (Self::Concat(a), Self::Concat(b)) if a.len() == b.len() => concat(a, b),
            (left, right) if left.rank() == Some(RANK_INT32) && right.rank() == Some(RANK_INT32) => integers(left, right),
            (left, right) => match (left.objects(), right.objects(), left.rank(), right.rank()) {
                (Some(a), Some(b), ..) => super::union::union(a, b),
                (_, _, Some(a), Some(b)) => Self::of_rank(a.max(b)),
                _ => Self::Top,
            },
        }
    }
}

/// The kinds of one function: its parameters', what it returns, and every register's (then
/// every environment local's) before each instruction, `None` where control never reaches.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct FunctionKinds {
    pub(super) params: Vec<Val>,
    /// Its `this`: the object a construction of it builds, else `undefined`.
    pub(super) this: Val,
    pub(super) returns: Val,
    pub(super) states: Vec<Option<Vec<Val>>>,
    /// Whether the objects it allocates die when it returns (`heap::owns_region`).
    pub(super) region: bool,
}

impl FunctionKinds {
    fn called(params: Vec<Val>, this: Val) -> Self {
        Self { params, this, returns: Val::Unset, states: Vec::new(), region: false }
    }
}

/// A call the analysis saw: the callee, its arguments and its `this`.
pub(super) type Call = (u32, Vec<Val>, Val);

/// What a round of the analysis gathers beside each function's kinds: its calls, and the facts
/// it joins into the heap's (`heap::Facts`).
pub(super) struct Out {
    pub(super) calls: Vec<Call>,
    pub(super) facts: super::heap::Facts,
}

/// The kinds of the functions a residual program reaches from its entry, the module body
/// the program's function 0 wraps (`entry`), which the image's `main` runs.
pub(super) struct Analysis {
    pub(super) entry: u32,
    /// Each function's instructions, with the calls of small leaf closures unfolded (`bodies`).
    pub(super) bodies: super::bodies::Bodies,
    pub(super) functions: Vec<Option<FunctionKinds>>,
    pub(super) facts: super::heap::Facts,
    /// The classes whose objects carry their class word (`union::tagged`).
    pub(super) tagged: Vec<u32>,
}

/// The most passes over the program's functions before the analysis gives up.
const MOST_ROUNDS: usize = 64;

/// The kinds of `program`, or why it is not residual: solved over its own instructions, then again
/// over them with every call of a small leaf closure the first solution names unfolded
/// (`bodies::Bodies::unfolded`), where that solution holds.
pub(super) fn analyze(program: &ResidualProgram, kind: quench_runtime::SourceKind) -> Result<Analysis, String> {
    let first = analyze_bodies(program, super::bodies::Bodies::of(program), kind)?;
    match super::bodies::Bodies::unfolded(program, &first) {
        Some(bodies) => Ok(analyze_bodies(program, bodies, kind).unwrap_or(first)),
        None => Ok(first),
    }
}

/// The kinds of `program` with its functions' instructions `bodies`, whose entry is `kind`.
fn analyze_bodies(program: &ResidualProgram, bodies: super::bodies::Bodies, kind: quench_runtime::SourceKind) -> Result<Analysis, String> {
    let entry = module_body(program, kind)?;
    // One await of a non-thenable at the top level resumes before any other job can run, so it
    // folds (ops::await_value). A second suspension, or one inside a called function, interleaves
    // with the first's continuation and needs the resume frame this projection does not have.
    let imports = entry_imports(program, entry)?;
    let mut awaits = 0;
    let mut awaited_in = None;
    for index in 0..program.function_count() as u32 {
        for instruction in program.function(index as usize).instructions() {
            if instruction.op() == Op::Await {
                awaits += 1;
                awaited_in = Some(index);
            }
        }
    }
    if awaits > 1 || awaited_in.is_some_and(|function| function != entry) {
        return Err("a suspension other than one top-level await".into());
    }
    let mut functions: Vec<Option<FunctionKinds>> = vec![None; program.function_count()];
    let params = vec![Val::Undefined; usize::from(program.function(entry as usize).params)];
    *functions.get_mut(entry as usize).ok_or("no module body")? = Some(FunctionKinds::called(params, Val::Undefined));
    let mut facts = super::heap::Facts::new(program.function_count());
    for _ in 0..MOST_ROUNDS {
        let mut out = Out { calls: Vec::new(), facts: facts.clone() };
        let mut changed = false;
        for index in 0..functions.len() {
            let Some(current) = functions[index].clone() else { continue };
            let solved = solve((program, &bodies), index, &current, &functions, &facts, (entry, &imports), &mut out)?;
            changed |= solved != current;
            functions[index] = Some(solved);
        }
        for call in out.calls {
            changed |= enter(&mut functions, call)?;
        }
        changed |= out.facts != facts;
        facts = out.facts;
        if !changed {
            super::heap::mark_regions(&bodies, &mut functions);
            let tagged = super::union::tagged(&functions, &facts);
            return Ok(Analysis { entry, bodies, functions, facts, tagged });
        }
    }
    Err("the kinds did not settle".into())
}

/// Joins `call`'s arguments and `this` into its callee's: whether they changed.
fn enter(functions: &mut [Option<FunctionKinds>], (callee, arguments, this): Call) -> Result<bool, String> {
    let slot = functions.get_mut(callee as usize).ok_or("a call to no function")?;
    let known = slot.get_or_insert_with(|| FunctionKinds::called(Vec::new(), Val::Unset));
    let params: Vec<Val> = (0..arguments.len().max(known.params.len()))
        .map(|at| known.params.get(at).unwrap_or(&Val::Unset).join(arguments.get(at).unwrap_or(&Val::Undefined)))
        .collect();
    let this = known.this.join(&this);
    let changed = params != known.params || this != known.this;
    (known.params, known.this) = (params, this);
    Ok(changed)
}

/// The function that holds the module body: a module's top level is function 0, and a script's
/// program makes and returns it from the CommonJS wrapper
/// (`host::shared_vm::commonjs::WRAPPER_PREFIX`).
fn module_body(program: &ResidualProgram, kind: quench_runtime::SourceKind) -> Result<u32, String> {
    if kind == quench_runtime::SourceKind::Module {
        return Ok(0);
    }
    let code: Vec<WideInstruction> = program.function(0).instructions().collect();
    match code.as_slice() {
        [make, rest @ ..] if make.op() == Op::MakeClosure && rest.iter().all(|i| matches!(i.op(), Op::LoadConst | Op::Return)) => Ok(make.imm()),
        _ => Err("a program that is not one module body".into()),
    }
}

/// The entry's imported module namespaces and named exports, by environment slot: a module
/// binding is a host value the projection types, not a store the program makes.
fn entry_imports(program: &ResidualProgram, root: u32) -> Result<Vec<(usize, Val)>, String> {
    let function = program.function(root as usize);
    let mut imports = Vec::new();
    for binding in program.module_imports() {
        let namespace = module_namespace(&binding.source).ok_or_else(|| format!("the module {:?}", binding.source))?;
        let value = match &binding.imported {
            quench_runtime::bytecode::ModuleImportName::Namespace => Val::Module(namespace),
            quench_runtime::bytecode::ModuleImportName::Named(name) => module_export(&namespace, name)?,
        };
        let slot = function.local_atoms.iter()
            .position(|atom| program.atoms.get(*atom as usize) == Some(binding.local.as_str()))
            .ok_or_else(|| format!("the import {} has no environment slot", binding.local))?;
        imports.push((slot, value));
    }
    Ok(imports)
}

/// The namespace a module specifier names, where the residual projection has it.
fn module_namespace(source: &str) -> Option<Rc<str>> {
    match source.strip_prefix("node:").unwrap_or(source) {
        "readline" => Some(Rc::from("readline")),
        "readline/promises" => Some(Rc::from("readline/promises")),
        _ => None,
    }
}

/// A named export of a module namespace.
pub(super) fn module_export(namespace: &str, name: &str) -> Result<Val, String> {
    match (namespace, name) {
        ("readline" | "readline/promises", "createInterface") => Ok(Val::HostFunction(HostFunction::ReadlineCreateInterface)),
        (_, name) => Err(format!("the module export {name:?}")),
    }
}

/// What `transfer` reads beside the instruction: the program and the functions solved so far.
pub(super) struct Context<'a> {
    pub(super) program: &'a ResidualProgram,
    pub(super) bodies: &'a super::bodies::Bodies,
    pub(super) functions: &'a [Option<FunctionKinds>],
    pub(super) registers: usize,
    /// The function the instruction is in, and its `this`.
    pub(super) function: u32,
    pub(super) this: &'a Val,
    /// The heap's facts as the last round left them.
    pub(super) facts: &'a super::heap::Facts,
}

/// The instructions waiting to be transferred: a stack, and a bitset with one bit per pc that
/// is set while the pc is on the stack.
struct Worklist {
    pending: Vec<usize>,
    queued: Vec<u64>,
}

impl Worklist {
    /// A worklist for `len` instructions that starts with the entry, instruction 0.
    fn starting(len: usize) -> Self {
        Self { pending: vec![0], queued: vec![0; len.div_ceil(BITS)] }
    }

    /// Queues `pc` unless it already waits.
    fn push(&mut self, pc: usize) {
        let (word, mask) = bit(pc);
        if self.queued[word] & mask == 0 {
            self.queued[word] |= mask;
            self.pending.push(pc);
        }
    }

    /// The instruction to transfer next, now no longer queued.
    fn pop(&mut self) -> Option<usize> {
        let pc = self.pending.pop()?;
        let (word, mask) = bit(pc);
        self.queued[word] &= !mask;
        Some(pc)
    }
}

/// The bits of a queued-pc word.
const BITS: usize = u64::BITS as usize;

/// The word and mask of `pc`'s bit in a worklist's bitset.
fn bit(pc: usize) -> (usize, u64) {
    (pc / BITS, 1 << (pc % BITS))
}

/// Function `index`'s kinds for its parameters and `this` in `current`, solved forward from its entry.
fn solve((program, bodies): (&ResidualProgram, &super::bodies::Bodies), index: usize, current: &FunctionKinds, functions: &[Option<FunctionKinds>],
    facts: &super::heap::Facts, (root, imports): (u32, &[(usize, Val)]), out: &mut Out) -> Result<FunctionKinds, String> {
    let params = &current.params;
    let function = program.function(index);
    if function.rest || function.is_generator || !function.handlers.is_empty() {
        return Err(format!("function {index} is not a plain function"));
    }
    let code = bodies.code(index as u32);
    let registers = bodies.registers(index as u32);
    let cx = Context { program, bodies, functions, registers, function: index as u32, this: &current.this, facts };
    let mut entry = vec![Val::Undefined; registers + usize::from(function.locals)];
    for (slot, param) in entry.iter_mut().zip(params) {
        *slot = param.clone();
    }
    if index as u32 == root {
        for (slot, value) in imports {
            if let Some(local) = entry.get_mut(registers + slot) { *local = value.clone(); }
        }
    }
    let mut states: Vec<Option<Vec<Val>>> = vec![None; code.len()];
    let mut returns = Val::Unset;
    let mut work = Worklist::starting(code.len());
    states[0] = Some(entry);
    while let Some(pc) = work.pop() {
        let mut state = states[pc].clone().ok_or("an unreached instruction was queued")?;
        match transfer(&cx, pc, code[pc], &mut state, out)? {
            Some(value) => returns = returns.join(&value),
            None => propagate(&cx, &mut work, &mut states, (pc, code[pc]), &state)?,
        }
    }
    Ok(FunctionKinds { params: params.to_vec(), this: current.this.clone(), returns, states, region: false })
}

/// Joins `state`, the kinds after the instruction at `pc`, into each successor's kinds, queueing
/// every successor whose kinds changed.
fn propagate(cx: &Context<'_>, work: &mut Worklist, states: &mut [Option<Vec<Val>>], (pc, instruction): (usize, WideInstruction),
    state: &[Val]) -> Result<(), String> {
    let mut targets = Vec::new();
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |next| targets.push(next));
    for next in targets {
        let Some(state) = &super::heap::narrowed(cx, state, instruction, next != pc + 1) else { continue };
        let state = &super::ops::bounded(cx, state, instruction, next != pc + 1);
        let merged = match states.get(next).ok_or("a jump past the function")? {
            Some(old) => old.iter().zip(state).map(|(a, b)| a.join(b)).collect(),
            None => state.to_vec(),
        };
        if states[next].as_ref() != Some(&merged) {
            states[next] = Some(merged);
            work.push(next);
        }
    }
    Ok(())
}

/// The value of `operand` in `state`.
pub(super) fn operand(cx: &Context<'_>, state: &[Val], operand: Operand) -> Result<Val, String> {
    match operand.kind() {
        Some(OperandKind::Register) => {
            let register = usize::from(operand.register_index().ok_or("a register operand without its register")?);
            state.get(register).cloned().ok_or_else(|| "a register past the frame".into())
        }
        Some(OperandKind::Constant) => Ok(constant(cx.program, usize::from(operand.payload()))),
        _ => Err("an operand that is neither a register nor a constant".into()),
    }
}

/// The value of the program's constant `index`.
pub(super) fn constant(program: &ResidualProgram, index: usize) -> Val {
    match program.constants.get(index) {
        Some(Constant::Number(number)) if is_int32(*number) => integer(*number),
        Some(Constant::Number(_)) => Val::Number,
        Some(Constant::String(text)) => Val::Text(text.clone()),
        Some(Constant::Undefined) => Val::Undefined,
        Some(Constant::Null) => Val::Null,
        _ => Val::Top,
    }
}

/// The kind of the int32 constant `number`: an exact int32 of its magnitude, where narrower than any int32.
fn integer(number: f64) -> Val {
    let bits = number.abs().log2().ceil().max(0.0) as u8;
    if bits < INT32_BITS { Val::Exact(bits) } else { Val::Int32 }
}

/// Whether `number` is an int32 (and not -0).
pub(super) fn is_int32(number: f64) -> bool {
    number == f64::from(number as i32) && !(number == 0.0 && number.is_sign_negative())
}

/// Applies `instruction` at `pc` to `state`: the value it returns from the function, or `None`
/// where control goes on.
pub(super) fn transfer(cx: &Context<'_>, pc: usize, instruction: WideInstruction, state: &mut [Val],
    out: &mut Out) -> Result<Option<Val>, String> {
    let (instruction, returning) = instruction.split_return();
    if !returning && instruction.result_flags() != 0 {
        return Err(format!("{:?} with result flags", instruction.op()));
    }
    let value = match instruction.op() {
        Op::Return => return Ok(Some(register(state, instruction.register_a())?)),
        Op::Jump => return Ok(None),
        Op::JumpBinaryFalse => {
            super::ops::comparison(instruction.binary_operator_field(), &operand(cx, state, instruction.operand_b())?,
                &operand(cx, state, instruction.operand_c())?)?;
            return Ok(None);
        }
        Op::StoreEnvLocal => {
            let value = register(state, instruction.register_a())?;
            out.facts.store_env(cx.function, instruction.local_slot(), &value);
            *state.get_mut(cx.registers + instruction.local_slot()).ok_or("an environment local past the frame")? = value;
            return Ok(None);
        }
        Op::InitializeTdz => {
            *state.get_mut(cx.registers + instruction.local_slot()).ok_or("an environment local past the frame")? = Val::Undefined;
            return Ok(None);
        }
        Op::SetThisField | Op::SetField | Op::DefineField => {
            super::heap::store_field(cx, state, instruction, &mut out.facts)?;
            return Ok(None);
        }
        Op::JumpFalse | Op::JumpTrue => {
            return match register(state, instruction.register_a())? {
                Val::Boolean | Val::Unset => Ok(None),
                other => Err(format!("a branch on {other:?}")),
            };
        }
        Op::MakeConstArray => {
            super::heap::const_array(cx, pc, instruction, &mut out.facts)?;
            Val::Array(cx.function, pc as u32)
        }
        Op::DefineArrayElement => {
            super::heap::define_element(state, instruction, &mut out.facts)?;
            return Ok(None);
        }
        Op::Call => super::ops::call(cx, state, pc, instruction, &mut out.calls)?,
        Op::Construct => super::heap::construct(cx, state, instruction, &mut out.calls)?,
        Op::MakeClosure => {
            out.facts.parents[instruction.imm() as usize] = Some(cx.function);
            Val::Closure(instruction.imm())
        }
        _ => super::ops::value(cx, pc, instruction, state)?,
    };
    if returning {
        return Ok(Some(value));
    }
    *state.get_mut(usize::from(instruction.result_register())).ok_or("a result past the frame")? = value;
    Ok(None)
}

/// The value of `register` in `state`, which must be defined.
pub(super) fn register(state: &[Val], register: u16) -> Result<Val, String> {
    match state.get(usize::from(register)) {
        Some(Val::Top) => Err(format!("register {register} holds values of different kinds")),
        Some(value) => Ok(value.clone()),
        None => Err("a register past the frame".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module's top level is its own entry function; a script's is what the CommonJS wrapper makes.
    /// A module's top-level await of a value that is no thenable is that value: its lexical
    /// slot's dead zone opens (`InitializeTdz`) and the store follows, and the await resumes at
    /// once because a residual program has no pending job before it.
    #[test]
    fn a_module_await_of_a_non_thenable_is_its_value() {
        let program = quench_runtime::Engine::specialize_module_unspecialized(
            "const x = await 1; console.log(x + process.argv.length);", "await.mjs").unwrap();
        analyze(&program, quench_runtime::SourceKind::Module).unwrap();
    }

    /// A second suspension interleaves with the first's continuation, so the fold is unsound.
    #[test]
    fn more_than_one_await_needs_the_suspension_frame() {
        let program = quench_runtime::Engine::specialize_module_unspecialized("await 1; await 2;", "twice.mjs").unwrap();
        assert!(analyze(&program, quench_runtime::SourceKind::Module).is_err());
    }

    /// The whole demo's analysis reaches its host calls: imports, const/let, the one top-level
    /// await, the const array, the object literal, templates and the readline methods.
    #[test]
    fn the_readline_demo_analysis_reaches_its_host_calls() {
        let source = std::fs::read_to_string("../../quench-bench/primitives/p7_readline.js").unwrap();
        let program = quench_runtime::Engine::specialize_module_unspecialized(&source, "p7.mjs").unwrap();
        analyze(&program, quench_runtime::SourceKind::Module).unwrap();
    }

    #[test]
    fn a_module_entry_is_its_top_level_and_a_script_entry_is_the_wrapped_body() {
        let module = quench_runtime::Engine::specialize_module_unspecialized("await 0;", "entry.mjs").unwrap();
        assert_eq!(module_body(&module, quench_runtime::SourceKind::Module).unwrap(), 0);
        let wrapped = [crate::host::shared_vm::commonjs::WRAPPER_PREFIX, "console.log(1);", crate::host::shared_vm::commonjs::WRAPPER_SUFFIX].concat();
        let script = quench_runtime::Engine::specialize(&wrapped, "entry.js").unwrap();
        let entry = module_body(&script, quench_runtime::SourceKind::Script).unwrap();
        assert_ne!(entry, 0);
    }
}
