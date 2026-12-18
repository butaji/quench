//! Hot decoding caches, declared atom sets, slot declarations, and global declarations of a function.

use quench_stack::lazy::{Block, Lazy};
use std::convert::Infallible;

use super::*;

/// Evidence that justifies expanding a potentially looping activation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoopDemand {
    /// Native entry points and indirect branches need their targets up front.
    AtEntry,
    /// The general interpreter can measure work at each taken back edge.
    TakenEdges,
}

/// Entries after which a function's packed code is expanded into fixed-width instructions.
/// Decoding costs 1.5x the packed code's memory, so cold bootstrap and one-shot code keeps
/// decoding on the fly while repeatedly entered functions skip the per-dispatch unpacking.
/// With taken-edge accounting the lane can promote a hot loop directly from packed code.
pub(super) const HOT_DECODE_ENTRIES: u32 = 64;

#[derive(Debug, Default)]
pub(crate) struct HotDecoding {
    loops: std::cell::OnceCell<bool>,
    pub(super) entries: std::cell::Cell<u32>,
    // A thin pointer: every `Function` pays for this field, almost all stay cold.
    #[allow(clippy::box_collection)]
    pub(super) code: Lazy<HotCode>,
}

/// A hot function's expanded code: its packed instructions widened once (`HotDecoding::expand`).
pub(super) struct HotCode;

impl Block for HotCode {
    type Source = ();
    type Ready = Box<Vec<WideInstruction>>;
    type Ctx<'c> = (&'c [Instr], &'c [WideInstruction]);
    type Error = Infallible;

    fn materialize((): &(), (code, wide): Self::Ctx<'_>) -> Result<Self::Ready, Infallible> {
        Ok(code
            .iter()
            .map(|packed| widen(*packed, wide))
            .collect::<Vec<_>>()
            .into())
    }
}

// A clone can acquire different instructions (for instance, an inlining
// unit). Neither decoded code nor facts about the original may follow it.
impl Clone for HotDecoding {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl Function {
    /// Only installed bodies ask this question. Compiler rewrites use
    /// `loops` directly while the instruction stream is still mutable.
    pub(crate) fn dispatch_loops(&self) -> bool {
        *self.decoded.loops.get_or_init(|| self.loops())
    }

    /// Count an interpreted activation. Cold code and native-only programs
    /// need no decode scan during installation or snapshot restoration.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn interpreter_entry(&self, demand: LoopDemand) -> Option<&[WideInstruction]> {
        let cache = &self.decoded;
        if let Some(decoded) = cache.code.peek() {
            return Some(decoded);
        }
        let entries = cache.entries.get() + 1;
        cache.entries.set(entries);
        if entries >= HOT_DECODE_ENTRIES
            || (entries == 1 && demand == LoopDemand::AtEntry && self.dispatch_loops())
        {
            return Some(self.expand());
        }
        None
    }

    #[cold]
    #[inline(never)]
    fn expand(&self) -> &[WideInstruction] {
        self.decoded.code.get((&self.code, &self.wide)).as_slice()
    }

    /// A lane borrows a resident expansion. A cold lane's scratch decode
    /// dies with its derivation and never promotes the interpreter cache.
    pub fn lane_instructions(&self) -> std::borrow::Cow<'_, [WideInstruction]> {
        match self.decoded.code.peek() {
            Some(code) => std::borrow::Cow::Borrowed(code.as_slice()),
            None => std::borrow::Cow::Owned(self.instructions().collect()),
        }
    }
}

/// The back edges of a sequence of fixed-width instructions, in source order: each jump whose
/// target is its own or an earlier instruction, as (source pc, target pc). The one definition
/// of a loop's back edge; handler edges are not jumps and are not listed here.
#[inline]
pub fn back_edges_of(
    instructions: impl Iterator<Item = WideInstruction>,
) -> impl Iterator<Item = (usize, usize)> {
    instructions.enumerate().filter_map(|(pc, instruction)| {
        control_flow::jump_edge(instruction)
            .filter(|&target| target <= pc)
            .map(|target| (pc, target))
    })
}

/// A byte range of a program's source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceSpan {
    pub start: u32,
    pub end: u32,
}

/// Membership views of a function's declared-name lists, which stay the authority for
/// their order and serialization: a name's declaration kind is one lookup, not a scan.
/// Made only for a function with a list longer than `LOCAL_SLOT_SCAN`: a short list is
/// scanned, where a box of sets per called function held 9.6 MB of jsdom-d3-startup's peak.
#[derive(Clone, Debug, Default)]
pub(crate) struct DeclaredAtomSets {
    pub(super) global_lexical: crate::bitset::BitSet,
    pub(super) global_var: crate::bitset::BitSet,
    pub(super) global_immutable: crate::bitset::BitSet,
    pub(super) environment: crate::bitset::BitSet,
    /// Per local slot: whether its name is a global var, global lexical or immutable global
    /// declaration.
    pub(super) slots: Box<[SlotDeclaration]>,
    /// Each local name's first slot, for a function with more than `LOCAL_SLOT_SCAN` locals
    /// (a script root declaring thousands of globals); a smaller one scans its names.
    /// Sorted by name, one entry per name.
    pub(super) local_slots: Option<Box<[(Atom, u32)]>>,
}

/// Locals a name's slot is found among by a scan (`Function::local_slot`).
pub(super) const LOCAL_SLOT_SCAN: usize = 32;

/// Whether a local slot's name is among `global_var_atoms` and `global_lexical_atoms`.
/// What a root environment slot holds for the reads through it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootSlotRule {
    /// The binding itself.
    Binding,
    /// A Script's global lexical binding of this name: the slot itself until the realm
    /// retains the name, the realm's record from then on.
    GlobalLexical(Atom),
    /// A global var of this name: a property of the global object, which reads go through.
    GlobalVar(Atom),
    /// A module import, which reads go through.
    Import,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SlotDeclaration {
    pub(crate) global_var: bool,
    pub(crate) global_lexical: bool,
    /// Whether its name is an immutable global (`global_immutable_atoms`).
    pub(crate) global_immutable: bool,
}

impl SlotDeclaration {
    /// Whether no global declaration of its name reads past the slot: a Script root's slot
    /// that holds its binding alone (`ResidualProgram::root_slot_is_own_binding`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn binds_alone(self) -> bool {
        !(self.global_var || self.global_lexical || self.global_immutable)
    }
}

/// The names a Script's or eval's GlobalDeclarationInstantiation (EvalDeclarationInstantiation)
/// creates: lexical bindings, var-scoped names, hoisted functions, Annex B function vars and
/// the immutable (const and class) lexical names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlobalDeclarations {
    pub lexical: Vec<Atom>,
    pub var: Vec<Atom>,
    pub function: Vec<Atom>,
    pub annex_b_var: Vec<Atom>,
    pub immutable: Vec<Atom>,
    /// The realm index each lexical's binding holds, parallel to `lexical`. The declaration
    /// index a `LoadGlobalLexical` or `StoreGlobalLexical` op carries names it. Mapped at each
    /// instantiation (`Vm::map_global_lexical_slots`) and refreshed on a by-name fallback; a
    /// stale index is caught by the atom check of the read and costs only the by-name path.
    pub(crate) slots: Box<[std::cell::Cell<u16>]>,
}

impl GlobalDeclarations {
    /// The declarations, with no lexical mapped to a realm binding yet.
    pub fn new(
        lexical: Vec<Atom>,
        var: Vec<Atom>,
        function: Vec<Atom>,
        annex_b_var: Vec<Atom>,
        immutable: Vec<Atom>,
    ) -> Self {
        let slots: Box<[std::cell::Cell<u16>]> = lexical
            .iter()
            .map(|_| std::cell::Cell::new(NO_REALM_BINDING))
            .collect();
        Self {
            lexical,
            var,
            function,
            annex_b_var,
            immutable,
            slots,
        }
    }

    /// The declarations, boxed only when there are any.
    #[inline]
    pub fn boxed(self) -> Option<Box<Self>> {
        let empty = self.lexical.is_empty()
            && self.var.is_empty()
            && self.function.is_empty()
            && self.annex_b_var.is_empty()
            && self.immutable.is_empty();
        (!empty).then(|| Box::new(self))
    }
}
