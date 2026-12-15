//! The bytecode facts the BaseJIT regions and bodies read about a function's loops and calls: its
//! block leaders and successors, the registers an instruction writes, a parameter's register, the
//! natives a loop holds in place (`native_calls`), the element views a loop's arrays take, and the
//! kinds of run-time address an image names (`RelocKind`). What a tier emits comes from the staged
//! rows; these are the questions a region's planning asks of the bytecode.
use super::facts::{self, Observed, Point, Seeds, Text};
use super::*;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::Constant;
use quench_runtime::typed_ir::Type;

#[path = "region_facts/builtin_calls.rs"]
pub mod builtin_calls;
#[path = "region_facts/data_view_calls.rs"]
pub mod data_view_calls;
#[path = "region_facts/native_calls.rs"]
pub mod native_calls;
pub use native_calls::{inlines_in_loop, inlines_in_loop_call, native_method_call};
pub use quench_runtime::vm::engine_types::{ElementViews, StableFacts, TypeSummary};

#[quench_macros::ext(ElementViewsOps1)]
impl ElementViews {
    /// The views of arrays viewed both as `self` and as `other`: the same dense views, or typed
    /// views of the kind both name and of no kind where they differ; `None` for a mix.
    pub fn common(self, other: Self) -> Option<Self> {
        match (self, other) {
            (Self::Typed(left), Self::Typed(right)) => {
                Some(Self::Typed(if left == right { left } else { None }))
            }
            _ => (self == other).then_some(self),
        }
    }
}

/// The flat table holding each `(key, value)` at its key, sized to the largest key.
pub fn flat_table<T>(entries: impl IntoIterator<Item = (usize, T)>) -> Vec<Option<T>> {
    let entries: Vec<(usize, T)> = entries.into_iter().collect();
    let mut table: Vec<Option<T>> = Vec::new();
    table.resize_with(
        entries.iter().map(|(key, _)| key + 1).max().unwrap_or(0),
        || None,
    );
    for (key, value) in entries {
        table[key] = Some(value);
    }
    table
}

/// The PCs that begin basic blocks: the entry, every jump target and every instruction
/// after a jump.
pub fn leaders(instructions: &[WideInstruction]) -> BitSet {
    let mut leaders = BitSet::new(instructions.len());
    if !instructions.is_empty() {
        leaders.insert(0);
    }
    for (pc, instruction) in instructions.iter().enumerate() {
        let layout = instruction.op().control_flow_layout();
        if layout == ControlFlowLayout::BranchTable || layout.jumps() {
            // Every successor of a branch (a branch table's `Jump` rows included) starts a block,
            // and so does the instruction after a jump.
            let jump = layout.jumps().then_some(pc + 1);
            for target in quench_runtime::bytecode::instruction_successors(pc, *instruction)
                .into_iter()
                .chain(jump)
                .filter(|t| *t < instructions.len())
            {
                leaders.insert(target);
            }
        }
    }
    leaders
}

/// The registers `instruction` writes.
pub fn writes(instruction: WideInstruction) -> super::facts::Writes {
    instruction.written_registers().collect()
}

/// Runs the facts analysis over `instructions` from pc 0, every register entering as `initial` and no run seeds,
/// and hands `visit` the PC and the state before each reachable instruction.
pub(super) fn replay_facts(
    instructions: &[WideInstruction],
    constants: &[Constant],
    initial: &[Type],
    mut visit: impl FnMut(usize, &Point),
) {
    let blocks = leaders(instructions);
    let text = Text {
        entry: 0,
        instructions,
        leaders: &blocks,
        constants,
        written: &writes,
        own_shape: &|_| None,
        native_calls: true,
        raises: &[],
    };
    let seeds = Seeds {
        contracts: &[],
        observed: Observed::NONE,
        entering: &[],
        model: None,
        signless: &[],
    };
    facts::analyze_text(&text, initial, seeds).replay(&text, seeds, visit);
}

/// The last instruction before `pc` of `code` that writes `register`: the definition the register holds at `pc`.
pub(crate) fn defining_write(
    code: &[WideInstruction],
    pc: usize,
    register: Register,
) -> Option<usize> {
    (0..pc).rev().find(|at| {
        code[*at]
            .written_registers()
            .any(|written| written == register)
    })
}

/// What a run-time address in emitted code addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum RelocKind {
    /// The entry cell of function `key`.
    EntryCell,
    /// The `DirectCallee` descriptor of the call to function `key`.
    Descriptor,
    /// The dense capture words of function `key`.
    CaptureWords,
    /// The code's invalidation word.
    Invalidation,
    /// The address of `LaneHelper` number `key`.
    Helper,
    /// Slot `key` of the program's constant pool.
    ConstantPool,
    /// The atom of the program's table numbered `key`, in the VM that loads the code.
    Atom,
    /// The heap value numbered `key` of the image's recipes, built in the VM that loads the code.
    HeapValue,
    /// The shape numbered `key` of the image's recipes, interned in the VM that loads the code.
    Shape,
    /// The shape numbered `key` of the image's recipes as a field read guards it
    /// (`ic::SYMBOLIC_SHAPE`): where the VM that loads the code builds no such shape yet, an id no
    /// record has (`symbols::UNBUILT_SHAPE`), so the guard misses and the read asks the VM's caches.
    GuardShape,
    /// The prototype link of the holder a prototype method read names by its guard key
    /// (`staged::ImageWord::HolderLink`): a link no receiver has where the holder does not resolve.
    HolderLink,
    /// The value that holder's slot holds when the code links (`staged::ImageWord::HolderValue`).
    HolderValue,
    /// The layout id of the objects a construction makes, by a field guard key
    /// (`staged::ImageWord::Layout`): an id no record has where the guard does not resolve.
    GuardLayout,
}

impl RelocKind {
    /// The kind of an image word (`staged::ImageWord`).
    pub const fn of_image_word(word: quench_runtime::staged::ImageWord) -> Self {
        match word {
            quench_runtime::staged::ImageWord::HolderLink => Self::HolderLink,
            quench_runtime::staged::ImageWord::HolderValue => Self::HolderValue,
            quench_runtime::staged::ImageWord::Layout => Self::GuardLayout,
        }
    }
}

impl RelocKind {}

/// The register parameter `index` enters in.
pub fn parameter_register(
    function: &quench_runtime::bytecode::Function,
    index: usize,
) -> Option<Register> {
    let index = u16::try_from(index)
        .ok()
        .filter(|index| *index < function.params)?;
    match function.parameter_registers {
        Some(base) => base.raw().checked_add(index).map(Register::from_raw),
        None => function
            .local_registers
            .iter()
            .find(|entry| entry.local == index)
            .map(|entry| entry.register),
    }
}
