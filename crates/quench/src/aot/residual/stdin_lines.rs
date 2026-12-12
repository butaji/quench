//! Standard input's lines in a residual program: readline's interface over `process.stdin`
//! (`createInterface({ input: process.stdin })`) iterated by `for await`. The interface, its async
//! iterator and its `next` method are host facts the build holds whole; a step's result and its
//! line are two words, the line's UTF-16 units' address (null past the last line) and count, which
//! the support object's input row answers (`input::quench_input_line`).
//!
//! A step is synchronous in the residual: the build-time run proved standard input the program's
//! sole pending source, so an `await` of a step resumes at once with its
//! result (`Operation::resumed`). That is Node's order where nothing else runs between the steps:
//! the async function that awaits them is called once, last, by the module body (`admitted`), and
//! awaits nothing else (`transfer`). A line is borrowed from the input's buffer until the next step,
//! so no step result or line may reach the heap (`confined`) or another function's frame but as a
//! line (`passed`), and a step forgets every one its frame holds (`stepped`).
use super::emit::{Emitter, Held};
use super::kinds::{self, Context, Val};
use super::lower::Edge;
use quench_layers::engine::closed::{self, FieldAt, Rep};
use quench_layers::engine::closed_code as code;
use quench_runtime::ResidualProgram;
use quench_runtime::bytecode::{
    ControlFlowLayout, FieldLookup, Function, ModuleImportName, WideInstruction,
};
use quench_runtime::staged::Operation;
use quench_runtime::staged::meaning;
use quench_runtime::typed_ir::IntRange;

/// The exports of Node's built-in modules the residual gives a meaning (`Val::Export`): module, then export.
pub(super) const EXPORTS: [(&str, &str); 1] = [("readline", "createInterface")];
const CREATE_INTERFACE: u8 = 0;

/// The scheme a built-in module's specifier may carry (`node:readline`).
const BUILTIN_SCHEME: &str = "node:";

/// The site `Val::Length` and `Val::Below` name for the current line: no array literal is at it, as no function has
/// this index.
pub(super) const LINE_SITE: (u32, u32) = (u32::MAX, u32::MAX);

/// The values a code unit takes: `charCodeAt` of a line at an index below its length.
pub(super) const UNITS: IntRange = IntRange {
    min: 0,
    max: u16::MAX as i64,
};

std::thread_local! {
    /// Whether the build-time run proved standard input the sole pending source, set by `begin`.
    static STDIN_ALONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Starts the analysis of a program whose build-time run proved (`stdin_alone`) or did not prove standard input its
/// sole pending source.
pub(super) fn begin(stdin_alone: bool) {
    STDIN_ALONE.with(|cell| cell.set(stdin_alone));
}

/// Binds the program's imports in the environment of its module body `entry`, as the linker does before the body
/// runs: the local each import declares (the body's slot of that name) holds what the import names (`export`).
pub(super) fn link(program: &ResidualProgram, entry: u32, facts: &mut super::heap::Facts) {
    let locals = &program.function(entry as usize).local_atoms;
    for binding in program.module_imports() {
        let module = binding
            .source
            .strip_prefix(BUILTIN_SCHEME)
            .unwrap_or(&binding.source);
        let named = |atom: &u32| program.atoms.get(*atom as usize) == Some(binding.local.as_str());
        if let Some(slot) = locals.iter().position(named) {
            facts.store_env(entry, slot, &export(module, &binding.imported));
        }
    }
}

/// What an import of `imported` from `module` names: an export the residual gives a meaning, where the host's export
/// table holds it; any other is `Top`, which no instruction reads.
fn export(module: &str, imported: &ModuleImportName) -> Val {
    let ModuleImportName::Named(name) = imported else {
        return Val::Top;
    };
    let exported = crate::host::shared_vm::builtin_export_names(module).contains(name);
    match EXPORTS
        .iter()
        .position(|row| *row == (module, name.as_str()))
    {
        Some(at) if exported => Val::Export(at as u8),
        _ => Val::Top,
    }
}

/// Whether async `function` runs as a plain one: the build-time run proved standard input the sole pending source,
/// so each of its awaits, which `transfer` admits only of a step, resumes at once.
pub(super) fn plain_async(function: &Function) -> bool {
    function.is_async && STDIN_ALONE.with(std::cell::Cell::get)
}

/// Checks that no `finally` routing of `function` runs (`Handler::return_target`, which no row states): no state
/// reaches such a handler, and no instruction its range protects returns. A `for await`'s close handler is one,
/// reached only where the loop's body raises.
pub(super) fn unrouted(
    function: &Function,
    code: &[WideInstruction],
    states: &super::states::States,
) -> Result<(), String> {
    let reached = |pc: usize| states.reached(pc);
    for handler in function
        .handlers
        .iter()
        .filter(|h| h.return_target.is_some())
    {
        let range = handler.start as usize..handler.end as usize;
        let returns = range.filter(|pc| reached(*pc)).any(|pc| returns(code[pc]));
        if reached(handler.target as usize) || returns {
            return Err("a finally that runs".into());
        }
    }
    Ok(())
}

/// Whether `instruction` returns from its frame: a returning instruction's result, or an end of the frame that
/// throws nothing.
fn returns(instruction: WideInstruction) -> bool {
    let (instruction, returning) = instruction.split_return();
    returning
        || (instruction.op().control_flow_layout() == ControlFlowLayout::Terminal
            && !Operation::<u64, ()>::is_throw(instruction))
}

/// The kinds an iteration step's rows leave (`None` where the instruction is no such row): an await of a step's
/// promise resumes with its result (`Some(Some(LineStep))`); the result check of a step and the loop's cleanup entry
/// for the iterator define nothing (`Some(None)`).
pub(super) fn transfer(
    performed: Option<&Operation<u64, ()>>,
    instruction: WideInstruction,
    state: &[Val],
) -> Result<Option<Option<Val>>, String> {
    let kind = |register| kinds::register(state, register);
    use quench_runtime::staged::meaning_facts as facts;
    if let Some(register) = facts::iterator_result_checked(performed) {
        return Ok(matches!(kind(register)?, Val::LineStep | Val::Unset).then_some(None));
    }
    if let Some(iterator) = facts::iterator_cleanup_pushed(performed) {
        return Ok(matches!(kind(iterator)?, Val::LineIterator | Val::Unset).then_some(None));
    }
    if facts::is_iterator_cleanup_pop_operation(performed) {
        return Ok(Some(None));
    }
    if !facts::is_await_operation(performed) {
        return Ok(None);
    }
    Ok(Some(Some(match kind(instruction.register_b())? {
        Val::LinePromise => Val::LineStep,
        Val::Unset => Val::Unset,
        other => return Err(format!("an await of {other:?}")),
    })))
}

/// Forgets every borrow of the current line the frame holds where `instruction` calls `next`: the step may move the
/// line, so a read of one held across it ends the residual program (`Val::Top`).
pub(super) fn stepped(state: &mut [Val], instruction: WideInstruction) {
    if state.get(usize::from(instruction.register_b())) == Some(&Val::LineNext) {
        state
            .iter_mut()
            .filter(|kind| kind.borrowed())
            .for_each(|kind| *kind = Val::Top);
    }
}

/// Whether `kind` reads the input: the iterator, its `next`, or a step's promise or result.
fn reads_input(kind: &Val) -> bool {
    matches!(
        kind,
        Val::LineIterator | Val::LineNext | Val::LinePromise | Val::LineStep
    )
}

/// Checks a call's arguments and `this`: a line passes (the callee runs before the next step), but nothing that
/// steps the input or holds a step does, so only the async function's frame steps.
pub(super) fn passed<'a>(mut values: impl Iterator<Item = &'a Val>) -> Result<(), String> {
    match values.find(|kind| reads_input(kind)) {
        Some(kind) => Err(format!("a call passing {kind:?}")),
        None => Ok(()),
    }
}

/// Checks the settled kinds: no async function throws (its promise settles unobserved, so a rejection would be
/// Node's unhandled one), and the heap holds no borrow of the current line and nothing that steps the input.
pub(super) fn confined(
    program: &ResidualProgram,
    bodies: &super::bodies::Bodies,
    functions: &[Option<kinds::FunctionKinds>],
    facts: &super::heap::Facts,
) -> Result<(), String> {
    let throwing = functions.iter().enumerate().find(|(index, kinds)| {
        kinds
            .as_ref()
            .is_some_and(|kinds| kinds.throws != Val::Unset)
            && program.function(bodies.origin(*index as u32)).is_async
    });
    if let Some((index, _)) = throwing {
        return Err(format!("async function {index} may throw"));
    }
    let mut escaped = None;
    facts.each_kind(&mut |kind| {
        if kind.borrowed() || reads_input(kind) {
            escaped.get_or_insert(*kind);
        }
    });
    match escaped {
        Some(kind) => Err(format!("the heap holds {kind:?}")),
        None => Ok(()),
    }
}

/// Checks the calls of async functions among `functions`, which the call at `pc` may run: the module body calls the
/// one closure once, as its last effect, so its steps run where Node's would.
pub(super) fn admitted(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    functions: &[u32],
) -> Result<(), String> {
    for function in functions.iter().copied() {
        if !cx.program.function(cx.bodies.origin(function)).is_async {
            continue;
        }
        let callee = state.get(usize::from(instruction.register_b()));
        let closure = matches!(callee, Some(Val::Closure(f) | Val::Bound(f)) if *f == function);
        if cx.function != cx.facts.entry || !closure || !last(cx.bodies.code(cx.function), pc) {
            return Err(format!(
                "a call of async function {function} other than the module body's last"
            ));
        }
    }
    Ok(())
}

/// Whether the instruction at `pc` of `code` runs at most once and nothing observable runs after it: no instruction
/// past it is observable or jumps back to it or before it.
fn last(code: &[WideInstruction], pc: usize) -> bool {
    code.iter().enumerate().skip(pc).all(|(at, instruction)| {
        let mut back = false;
        quench_runtime::bytecode::for_each_instruction_successor(at, *instruction, |next| {
            back |= next <= pc
        });
        !back && (at == pc || !instruction.observable())
    })
}

/// The value field `name` of `base` reads, where `base` is a value of the lines (`None` for any other base).
pub(super) fn field(base: &Val, name: Option<&str>) -> Result<Option<Val>, String> {
    Ok(Some(match (base, name) {
        (Val::Process, Some("stdin")) => Val::Stdin,
        (Val::LineIterator, Some("next")) => Val::LineNext,
        (Val::LineStep, Some("done")) => Val::Boolean,
        (Val::LineStep, Some("value")) => Val::Line,
        (Val::Line, Some("length")) => Val::Length(super::kinds::Bound {
            site: LINE_SITE,
            holder: super::kinds::UNHELD,
        }),
        (Val::Line, Some("charCodeAt")) => Val::CharCodeAt,
        (base @ (Val::Stdin | Val::Lines | Val::Line | Val::Export(_)), name) => {
            return Err(format!("the field {name:?} of {base:?}"));
        }
        (base, name) if reads_input(base) => return Err(format!("the field {name:?} of {base:?}")),
        _ => return Ok(None),
    }))
}

/// The async iterator of `base`: the interface's, which steps its lines.
pub(super) fn async_iterator(base: &Val) -> Result<Val, String> {
    match base {
        Val::Lines => Ok(Val::LineIterator),
        Val::Unset => Ok(Val::Unset),
        other => Err(format!("the async iterator of {other:?}")),
    }
}

/// The value a call of `callee`, a value of the lines, answers: `createInterface`'s interface, or `next`'s promise.
pub(super) fn call(cx: &Context<'_>, callee: &Val, arguments: &[Val]) -> Result<Val, String> {
    match (callee, arguments) {
        (Val::Export(CREATE_INTERFACE), [Val::Object(class)]) => interface(cx, *class),
        (Val::Export(_), [Val::Unset]) => Ok(Val::Unset),
        (Val::LineNext, []) => Ok(Val::LinePromise),
        (callee, arguments) => Err(format!("a call of {callee:?} with {arguments:?}")),
    }
}

/// The options of Node's `createInterface` the residual gives a meaning, by their API name.
#[derive(Clone, Copy)]
enum InterfaceOption {
    Input,
    CrlfDelay,
}

impl InterfaceOption {
    const NAMES: [(&'static str, Self); 2] =
        [("input", Self::Input), ("crlfDelay", Self::CrlfDelay)];

    /// The option an options object's field `name` sets (`None` for a field Node's API does not read here).
    fn named(name: Option<&str>) -> Option<Self> {
        Self::NAMES
            .iter()
            .find(|(api, _)| Some(*api) == name)
            .map(|(_, option)| *option)
    }
}

/// The interface `createInterface` makes of an options object of `class`: its `input` is standard input, and its
/// `crlfDelay`, where it has one, is `Infinity` (a `\r\n` across reads is one line ending, as the input row reads
/// it; a finite delay pairs them as Node does wherever the second read comes within it).
fn interface(cx: &Context<'_>, class: u32) -> Result<Val, String> {
    let fields = cx
        .facts
        .classes
        .get(class as usize)
        .map_or(&[][..], Vec::as_slice);
    for part in super::reuse::LAYOUT..=fields.len() as u32 {
        super::reuse::note(|reads| reads.class((class, part)));
    }
    let infinite = |at: u8| super::ops::FROZEN_NUMBERS[usize::from(at)].1 == f64::INFINITY;
    let mut input = false;
    for (atom, kind) in fields {
        let name = cx.program.atoms.get(*atom as usize);
        match (InterfaceOption::named(name), kind) {
            (Some(InterfaceOption::Input), Val::Stdin) => input = true,
            (Some(InterfaceOption::CrlfDelay), Val::Frozen(at)) if infinite(*at) => {}
            (_, Val::Unset) => {}
            (_, kind) => return Err(format!("createInterface with {name:?} of {kind:?}")),
        }
    }
    match input || !cx.facts.settled() {
        true => Ok(Val::Lines),
        false => Err("createInterface of no standard input".into()),
    }
}

/// Whether the instruction is an await of a step, which resumes with the step's result (`ClosedPlans::resumes`).
pub(super) fn resumes(state: &[Val], instruction: WideInstruction) -> bool {
    if !meaning::is_await(instruction) {
        return false;
    }
    let value = instruction.register_b();
    state.get(usize::from(value)) == Some(&Val::LinePromise)
}

/// Whether the instruction is a loop's cleanup entry for an iterator, which the residual's frame keeps none of: no
/// abrupt exit of the loop runs (`unrouted`) (`ClosedPlans::cleanup`).
pub(super) fn cleans(instruction: WideInstruction) -> bool {
    meaning::is_iterator_cleanup_push(instruction) || meaning::is_iterator_cleanup_pop(instruction)
}

impl Emitter<'_, '_> {
    /// A call of `next`: the input row's next line, its units' address and count.
    pub(super) fn next_line(&mut self) -> Result<Held, String> {
        match self.edge_call(Edge::InputLine, &[])[..] {
            [units, count] => Ok(Held::Bytes(units, count)),
            _ => Err("an input row of no line".into()),
        }
    }

    /// `charCodeAt` of the line in `receiver` at the index in `index`, which a comparison proved below its length.
    pub(super) fn line_unit(
        &mut self,
        state: &[Val],
        receiver: u16,
        index: u16,
    ) -> Result<Held, String> {
        let (Held::Bytes(units, _), Held::Number(index, kinds::RANK_INT32)) = (
            self.read(usize::from(receiver), &Val::Line),
            self.read(usize::from(index), &kinds::register(state, index)?),
        ) else {
            return Err("a charCodeAt of no line".into());
        };
        let unit = closed::wide_unit(self.b, units, index);
        Ok(Held::Number(unit, kinds::RANK_INT32))
    }

    /// Where a field of a step's result or a line is (`None` for any other base `kind`): `done` whether the line's
    /// address is null, `value` the line's words, which go to the result here (the row writes no word), and `length`
    /// its count.
    pub(super) fn line_field(
        &mut self,
        instruction: WideInstruction,
        slot: usize,
        kind: &Val,
        result: &Val,
    ) -> Result<Option<FieldAt>, String> {
        if !matches!(kind, Val::LineStep | Val::Line) {
            return Ok(None);
        }
        let Held::Bytes(units, count) = self.read(slot, kind) else {
            return Err("a line of no words".into());
        };
        Ok(Some(FieldAt::Known(match result {
            Val::Boolean => Some((code::is_null(self.b, units), Rep::Byte)),
            Val::Length(_) => Some((code::count(self.b, count), Rep::Int32)),
            Val::Line => {
                let destination = usize::from(instruction.result_register());
                self.write(destination, &Val::Line, Held::Bytes(units, count));
                None
            }
            _ => None,
        })))
    }
}

/// The frame slot of a named field read's base: its register, or the local past the `registers`; `None` for `this`.
pub(super) fn base_slot(instruction: WideInstruction, registers: usize) -> Option<usize> {
    let Some(FieldLookup::Atom { base, .. }) = super::heap::field_lookup_if_role(instruction)
    else {
        return None;
    };
    base.register_index()
        .map(usize::from)
        .or_else(|| base.local_index().map(|slot| registers + usize::from(slot)))
}
