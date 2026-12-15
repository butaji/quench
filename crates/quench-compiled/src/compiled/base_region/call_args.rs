//! The arguments a call passes as Numbers, planned into its direct row (`CallRecord::proven_args`): the facts analysis
//! (`facts::analyze_text`) run over the enclosing function's bytecode from pc 0, every register starting unknown except the
//! declared Number parameters (`declared::entry_numbers`) and the pinned webs the body's entry guards at its header
//! (`entry_pins`: int32s and doubles), which every entry checks before pc 0 runs. A call's argument is proven where its register holds a Number at the call on every path. The analysis is an
//! invariant of the bytecode, as `exact.rs` relies on: a region or resume stub enters only in states it covers.

use super::super::facts::{self, Observed, Point, Seeds, Text};
use super::super::region_facts::{leaders, writes};
use super::call_plan::{CallForm, CallShape};
use super::link::INT32_BIT;
use super::plan::Homes;
use super::span::Span;
use super::webs::Webs;
use quench_runtime::bytecode::{Constant, Function, Register, WideInstruction};
use quench_runtime::typed_ir::Type;

/// The frame registers of the pinned int32 and double webs the body's entry guards at its header (`entry_rows`'s pin
/// rows, which every entry runs): `(int32s, doubles)`.
pub fn entry_pins(homes: &Homes, webs: &Webs, span: &Span) -> (Vec<Register>, Vec<Register>) {
    let entered = webs.entry_live(span);
    let held = |web: &Register| entered.contains(&web.index());
    let ints = homes
        .pins
        .iter()
        .filter(|(_, web)| held(web))
        .map(|(_, web)| homes.original(*web))
        .collect();
    let doubles = homes
        .floats
        .iter()
        .filter(|(_, web)| held(web))
        .map(|(_, web)| homes.original(*web))
        .collect();
    (ints, doubles)
}

/// Per PC of `function`, the mask of its call's arguments proven Numbers (bit `k`: argument `k`) and int32s (bit
/// `INT32_BIT + k`, which implies bit `k`), zero where no call is
/// or no argument is proven; `None` where the analysis models less than the function does (`exact::exact_pcs`'s conditions).
pub fn proven_arguments(
    function: &Function,
    constants: &[Constant],
    numbers: &[Register],
    ints: &[Register],
) -> Option<Box<[u64]>> {
    let initial = initial_types(function, numbers, ints);
    analyze_unseeded(
        function,
        constants,
        &initial,
        |len| vec![0u64; len],
        |masks, pc, instruction, point| {
            if CallForm::of(instruction) == Some(CallForm::Plain) {
                let shape = CallShape::of(pc as u32, instruction, CallForm::Plain);
                masks[pc] = argument_mask(&shape, point);
            }
        },
    )
    .map(Vec::into_boxed_slice)
}

/// Runs the unseeded facts analysis over `function` from pc 0 with `initial` register types,
/// initializing accumulator state from the decoded instruction count and visiting every
/// replayed point; returns `None` where the analysis models less than `function` does.
pub(super) fn analyze_unseeded<R>(
    function: &Function,
    constants: &[Constant],
    initial: &[Type],
    init: impl FnOnce(usize) -> R,
    mut visit: impl FnMut(&mut R, usize, WideInstruction, &Point),
) -> Option<R> {
    if !is_modelled(function) {
        return None;
    }
    let instructions: Vec<WideInstruction> = function.instructions().collect();
    let blocks = leaders(&instructions);
    let text = Text {
        entry: 0,
        instructions: &instructions,
        leaders: &blocks,
        constants,
        written: &writes,
        own_shape: &|_| None,
        native_calls: true,
        raises: &[],
    };
    let seeds = unseeded();
    let mut state = init(instructions.len());
    facts::analyze_text(&text, initial, seeds).replay(&text, seeds, |pc, point| {
        visit(&mut state, pc, instructions[pc], point);
    });
    Some(state)
}

fn unseeded() -> Seeds<'static> {
    Seeds {
        contracts: &[],
        observed: Observed::NONE,
        entering: &[],
        model: None,
        signless: &[],
    }
}

/// Whether the analysis models `function` in full: no handler, generator, async body, dynamic scope access or
/// `arguments` object.
fn is_modelled(function: &Function) -> bool {
    function.handlers.is_empty()
        && !function.kind.is_generator()
        && !function.kind.is_async()
        && !function.has_dynamic_scope_access()
        && function.arguments_slot.is_none()
}

/// The entry type of each register: `ANY`, except the declared Number and int32 registers.
fn initial_types(function: &Function, numbers: &[Register], ints: &[Register]) -> Vec<Type> {
    let mut initial = vec![Type::ANY; usize::from(function.registers)];
    for &register in numbers {
        initial[register.index()] = Type::NUMBER;
    }
    for &register in ints {
        initial[register.index()] = Type::INT32;
    }
    initial
}

/// The mask of the call `shape`'s arguments that hold Numbers and int32s at the point `point`.
fn argument_mask(shape: &CallShape, point: &Point) -> u64 {
    (0..u32::from(shape.argc).min(INT32_BIT)).fold(0u64, |mask, k| {
        let register = shape.window.offset(k as u16);
        mask | argument_bits(point, register, k)
    })
}

/// The mask bits of argument `k` in `register`: bit `k` where it holds a Number, bit `INT32_BIT + k` where an int32.
fn argument_bits(point: &Point, register: Register, k: u32) -> u64 {
    let number = if point.holds_number(register) {
        1u64 << k
    } else {
        0
    };
    let int32 = if point.holds_int32(register) {
        1u64 << (INT32_BIT + k)
    } else {
        0
    };
    number | int32
}

/// The proven-argument masks of one compile (`proven_arguments`), made on the first direct call that reads them and
/// kept on the function for its seeds (`FunctionCaches::proven_args`): a compile with no direct call runs no analysis,
/// and a recompile from the same seeds reruns none. The analysis reads the bytecode and the seeds alone.
pub struct ProvenArgs<'a> {
    pub function: &'a Function,
    pub constants: &'a [Constant],
    pub numbers: Vec<Register>,
    pub ints: Vec<Register>,
    masks: std::cell::OnceCell<std::rc::Rc<[u64]>>,
}

impl<'a> ProvenArgs<'a> {
    #[quench_macros::test_visible]
    pub fn new(
        function: &'a Function,
        constants: &'a [Constant],
        mut numbers: Vec<Register>,
        mut ints: Vec<Register>,
    ) -> Self {
        numbers.sort_unstable();
        ints.sort_unstable();
        numbers.dedup();
        ints.dedup();
        Self {
            function,
            constants,
            numbers,
            ints,
            masks: std::cell::OnceCell::new(),
        }
    }

    /// The mask of the call at `pc`.
    pub fn at(&self, pc: usize) -> u64 {
        self.masks
            .get_or_init(|| {
                let cache = &self.function.caches().proven_args;
                let key = (self.numbers.as_slice(), self.ints.as_slice());
                if let Some(hit) = cache
                    .borrow()
                    .iter()
                    .find(|(n, i, _)| (&n[..], &i[..]) == key)
                {
                    return hit.2.clone();
                }
                let masks: std::rc::Rc<[u64]> =
                    proven_arguments(self.function, self.constants, &self.numbers, &self.ints)
                        .unwrap_or_default()
                        .into();
                let mut cache = cache.borrow_mut();
                if cache.len() >= quench_runtime::bytecode::PROVEN_ARGS_SEEDS {
                    cache.remove(0);
                }
                cache.push((
                    self.numbers.clone().into(),
                    self.ints.clone().into(),
                    masks.clone(),
                ));
                masks
            })
            .get(pc)
            .copied()
            .unwrap_or(0)
    }
}
