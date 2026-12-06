//! Method calls on a union in a residual program (`union`): the closure each receiver class calls, or the
//! throw of a class with no method, and the join of what the calls return.
use super::*;

/// What a method call on a union does for one receiver class: calls the class's closure (`Call`), or throws the
/// TypeError of calling the `undefined` its read gives a class with no method (`Throws`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::aot::residual) enum Target {
    Call(u32, u32),
    Throws(u32),
}

impl Target {
    /// The class the target is for.
    pub(in crate::aot::residual) fn class(&self) -> u32 {
        match self {
            Self::Call(class, _) | Self::Throws(class) => *class,
        }
    }
}

/// What a `Method(atom)` call at `pc` does per receiver class: calls the class's closure, or, for a class with no
/// method, throws the TypeError of calling `undefined` (`Throws`). The receiver must be the object the method was read
/// from (a receiver of another class would call another closure), so the read and the call must share a straight run
/// (`read_by_call`).
pub(in crate::aot::residual) fn targets(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    atom: u32,
) -> Result<Vec<Target>, String> {
    let receiver = instruction.register_c();
    if !read_by_call(cx.bodies.code(cx.function), pc, instruction, atom) {
        return Err("a method of a union called on another receiver".into());
    }
    let classes = match register(state, receiver)? {
        Val::Union(classes, _) => classes,
        Val::Unset => return Ok(Vec::new()),
        other => return Err(format!("a union's method called on {other:?}")),
    };
    classes
        .get()
        .iter()
        .map(|class| match cx.facts.method(*class, atom) {
            Some(Val::Closure(function)) => Ok(Target::Call(*class, *function)),
            None => Ok(Target::Throws(*class)),
            _ => Err("a union's method that is no one closure".into()),
        })
        .collect()
}

/// The closures the `Call` targets run.
pub(in crate::aot::residual) fn callees(targets: &[Target]) -> Vec<u32> {
    targets
        .iter()
        .filter_map(|target| match target {
            Target::Call(_, function) => Some(*function),
            Target::Throws(_) => None,
        })
        .collect()
}

/// What the throws of `functions` join: each function's `throws` (`FunctionKinds::throws`).
pub(in crate::aot::residual) fn thrown_by(cx: &Context<'_>, functions: &[u32]) -> Val {
    functions.iter().fold(Val::Unset, |thrown, function| {
        let throws = cx
            .functions
            .get(*function as usize)
            .and_then(Option::as_ref)
            .map_or(Val::Unset, |kinds| kinds.throws.clone());
        thrown.join(&throws)
    })
}

/// Whether the call at `pc` is a method call on a union with a class that has no method, which throws
/// (`union::Target::Throws`).
pub(in crate::aot::residual) fn not_callable(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
) -> bool {
    if instruction.op().control_flow_layout() != quench_runtime::bytecode::ControlFlowLayout::Call {
        return false;
    }
    let Some(Val::Method(atom)) = state.get(usize::from(instruction.register_b())) else {
        return false;
    };
    targets(cx, state, pc, instruction, *atom).is_ok_and(|targets| {
        targets
            .iter()
            .any(|target| matches!(target, Target::Throws(_)))
    })
}

/// Whether the straight run of instructions before the call at `pc` reads method `atom` of the
/// call's receiver into its callee and then writes neither, with no jump into the run.
// Why: matches the GetField opcode and its field lookup by hand to see whether a method read feeds the call.
// Delete by: a reads-by-call query on the staged row (staged/effects.rs) should answer this, replacing the opcode match.
fn read_by_call(code: &[WideInstruction], pc: usize, call: WideInstruction, atom: u32) -> bool {
    let entered = jump_targets(code);
    let (callee, receiver) = (call.register_b(), call.register_c());
    let mut at = pc;
    while at > 0 && !entered.contains(at) {
        at -= 1;
        let read = code[at];
        if read.written_registers().any(|written| written == callee) {
            return is_get_field_opcode(read)
                && matches!(read.field_lookup(), Some(FieldLookup::Atom { atom: read_atom, base, .. })
                if read_atom == atom && base != FieldBase::THIS && base.register_index().is_some_and(|base| {
                    base == receiver || copies(code, &entered, at, base, receiver)
                }));
        }
        let mut only_on = true;
        quench_runtime::bytecode::for_each_instruction_successor(at, read, |next| {
            only_on &= next == at + 1
        });
        if !only_on || read.written_registers().any(|written| written == receiver) {
            return false;
        }
    }
    false
}

/// Whether registers `a` and `b` hold one value at `pc`: the straight run before it copies one into the other (a
/// register copy), and nothing in the run writes either after the copy.
fn copies(code: &[WideInstruction], entered: &BitSet, pc: usize, a: Register, b: Register) -> bool {
    let mut at = pc;
    while at > 0 && !entered.contains(at) {
        at -= 1;
        let step = code[at];
        // A register copy (the catalog's register-copy column) of one into the other.
        if step.op().copies_register() {
            let copy = (step.result_register(), step.register_b());
            if copy == (a, b) || copy == (b, a) {
                return true;
            }
        }
        if step
            .written_registers()
            .any(|written| written == a || written == b)
        {
            return false;
        }
    }
    false
}

/// Which instructions a jump reaches other than by falling through.
fn jump_targets(code: &[WideInstruction]) -> BitSet {
    let mut entered = BitSet::new(code.len() + 1);
    for (at, instruction) in code.iter().enumerate() {
        quench_runtime::bytecode::for_each_instruction_successor(at, *instruction, |next| {
            if next != at + 1 && next < entered.len() {
                entered.insert(next);
            }
        });
    }
    entered
}

/// The value a `Method(atom)` call defines: the join of what its closures return; each closure
/// is called with its class's object as `this`. A class with no method throws instead (`targets`).
pub(in crate::aot::residual) fn call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    atom: u32,
    arguments: Vec<Val>,
    calls: &mut Vec<super::super::kinds::Call>,
) -> Result<Val, String> {
    let mut returns = Val::Unset;
    for target in targets(cx, state, pc, instruction, atom)? {
        let Target::Call(class, function) = target else {
            continue;
        };
        let this = if super::super::ops::reads_this(cx, function) {
            Val::Object(class)
        } else {
            Val::Undefined
        };
        calls.push((function, arguments.clone(), this, None));
        let known = cx
            .functions
            .get(function as usize)
            .and_then(Option::as_ref)
            .map_or(Val::Unset, |kinds| kinds.returns.clone());
        returns = returns.join(&known);
    }
    Ok(returns)
}
