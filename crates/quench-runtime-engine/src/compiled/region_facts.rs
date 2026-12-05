//! The bytecode facts the BaseJIT regions and bodies read about a function's loops and calls: its
//! block leaders and successors, the registers an instruction writes, a parameter's register, the
//! natives a loop holds in place (`native_calls`), the element views a loop's arrays take, and the
//! kinds of run-time address an image names (`RelocKind`). What a tier emits comes from the staged
//! rows; these are the questions a region's planning asks of the bytecode.
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::dataflow::BitSet;

#[path = "region_facts/builtin_calls.rs"]
pub(crate) mod builtin_calls;
#[path = "region_facts/data_view_calls.rs"]
pub(crate) mod data_view_calls;
#[path = "region_facts/native_calls.rs"]
pub(crate) mod native_calls;
pub(crate) use native_calls::{
    IN_PLACE_CALL, LOOKUPS, inlines_in_loop, inlines_in_loop_call, native_method_call,
};
pub(crate) use quench_runtime::vm::engine_types::{ElementViews, StableFacts, TypeSummary};

#[quench_macros::ext(ElementViewsOps1)]
impl ElementViews {
    /// The views of arrays viewed both as `self` and as `other`: the same dense views, or typed
    /// views of the kind both name and of no kind where they differ; `None` for a mix.
    pub(crate) fn common(self, other: Self) -> Option<Self> {
        match (self, other) {
            (Self::Typed(left), Self::Typed(right)) => {
                Some(Self::Typed(if left == right { left } else { None }))
            }
            _ => (self == other).then_some(self),
        }
    }
}

/// The flat table holding each `(key, value)` at its key, sized to the largest key.
pub(crate) fn flat_table<T>(entries: impl IntoIterator<Item = (usize, T)>) -> Vec<Option<T>> {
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
pub(crate) fn leaders(instructions: &[WideInstruction]) -> BitSet {
    let mut leaders = BitSet::with_capacity(instructions.len());
    if !instructions.is_empty() {
        leaders.insert(0);
    }
    for (pc, instruction) in instructions.iter().enumerate() {
        let layout = instruction.op().control_flow_layout();
        if layout == ControlFlowLayout::BranchTable || layout.jumps() {
            // Every successor of a branch (a branch table's `Jump` rows included) starts a block,
            // and so does the instruction after a jump.
            let jump = layout.jumps().then_some(pc + 1);
            for target in successors(pc, *instruction)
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

/// The PCs control may reach from the instruction at `pc`.
pub(crate) fn successors(
    pc: usize,
    instruction: WideInstruction,
) -> smallvec::SmallVec<[usize; 2]> {
    let mut targets = smallvec::SmallVec::new();
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |target| {
        targets.push(target)
    });
    targets
}

/// The registers `instruction` writes.
pub(crate) fn writes(instruction: WideInstruction) -> super::facts::Writes {
    instruction.written_registers().collect()
}

/// What a run-time address in emitted code addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum RelocKind {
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
    pub(crate) const fn of_image_word(word: quench_runtime::staged::ImageWord) -> Self {
        match word {
            quench_runtime::staged::ImageWord::HolderLink => Self::HolderLink,
            quench_runtime::staged::ImageWord::HolderValue => Self::HolderValue,
            quench_runtime::staged::ImageWord::Layout => Self::GuardLayout,
        }
    }
}

impl RelocKind {}

/// The register parameter `index` enters in.
pub(crate) fn parameter_register(
    function: &quench_runtime::bytecode::Function,
    index: usize,
) -> Option<Register> {
    let index = u16::try_from(index)
        .ok()
        .filter(|index| *index < function.params)?;
    match function.parameter_registers {
        Some(base) => base.checked_add(index),
        None => function
            .local_registers
            .iter()
            .find(|entry| entry.local == index)
            .map(|entry| entry.register),
    }
}
