//! The variables of a residual function: each frame slot's value is a variable of its key (`Key`), declared on first
//! use with its type, and the headers of growing arrays live in variables only inside loops (`Variables::looped`).
use super::super::kinds::Val;
use super::rank_type;
use quench_layers::engine::closed_code::frontend::{FunctionBuilder, Variable};
use quench_layers::engine::closed_code::ir::{self, types};
use std::collections::{BTreeMap, BTreeSet};

/// A variable's key: a frame slot (a register, then an environment local) and the numeric
/// rank or edge value it holds there.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(in crate::aot::residual) enum Key {
    Numeric(usize, u8),
    /// An argument's bytes and their length.
    Bytes(usize),
    Length(usize),
    /// A `+`'s captured operand (`kinds::Piece::Value`), by its pc and side: a number of its
    /// rank, or an argument's bytes and length.
    Piece(u32, u8, u8),
    PieceBytes(u32, u8),
    PieceLength(u32, u8),
    /// An object's address in a frame slot.
    Pointer(usize),
    /// A constructor's or method's object.
    This,
    /// The object pointer `this.F` holds as a field a store made available (`field_cache`), by atom.
    Field(u32),
    /// A boolean in a frame slot.
    Boolean(usize),
    /// Element `index` of the array literal at `pc`, built once per entry of this function: the
    /// value its definition stored, held in a variable of the element's kind (rank, or 0xff for a pointer).
    Element(u32, usize, u8),
    /// The parameter at positional argument `usize` on entry, saved for an `arguments` read (`Emitter::save_argument`),
    /// by rank (`POINTER_ELEMENT` for a pointer).
    Argument(usize, u8),
    /// The bytes and the length of a text parameter at positional argument `usize` on entry, saved the same way.
    ArgumentBytes(usize),
    ArgumentLength(usize),
    /// Where a region rewinds the arena to: its function's mark (`None`), or its top entering the loop at a head.
    Mark(Option<usize>),
    /// A bound closure's maker's environment record, its first parameter (`Facts::bound`).
    Environment,
    /// The environment record a function keeps (`Facts::records`), allocated at its entry.
    Record,
    /// A growing array's length word, held for the array in frame slot `usize` (`Variables::header`).
    GrownLength(usize),
    /// A growing array's values pointer, held for the array in frame slot `usize` (`Variables::header`).
    GrownValues(usize),
}

/// The rank byte of a pointer element (`Key::Element`).
pub(in crate::aot::residual) const POINTER_ELEMENT: u8 = u8::MAX;

/// The variables of one function, declared on first use with their type.
pub(in crate::aot::residual) struct Variables {
    map: BTreeMap<Key, Variable>,
    pointer: ir::Type,
    /// The growing arrays' sites (`Facts::grown`): an array of one of them holds its header in variables.
    grown: BTreeSet<(u32, u32)>,
    /// The registers the instruction being emitted reads at their stepped values (`loop_step::step_reads`).
    pub(in crate::aot::residual) steps: Vec<crate::aot::residual::loop_step::StepRead>,
    /// Each innermost loop of the function as `(head, latch)` (`loop_access::innermost_loops`): only inside one does a
    /// header live in variables. An outer loop's body calls (navier-stokes' `lin_solve2` calls `set_bnd` per sweep), and
    /// every header reloaded after its calls was a parameter of each loop head around it: eight of them for four arrays
    /// spilled through the whole nest. An inner loop loads its headers where it is entered, once per run of it.
    loops: Vec<(usize, usize)>,
    /// The pc of the instruction being emitted.
    pub(in crate::aot::residual) at: usize,
}

impl Variables {
    pub(in crate::aot::residual) fn new(
        pointer: ir::Type,
        grown: BTreeSet<(u32, u32)>,
        loops: Vec<(usize, usize)>,
    ) -> Self {
        Self {
            map: BTreeMap::new(),
            pointer,
            grown,
            steps: Vec::new(),
            loops,
            at: 0,
        }
    }

    /// Whether `pc` lies in a loop: a header read there each iteration stays in its variables, loaded where the loop is
    /// entered (`enters_loop`) and after each call in it; anywhere else a read loads it from the record, so straight code
    /// keeps no header live across it.
    pub(in crate::aot::residual) fn looped(&self, pc: usize) -> bool {
        self.loops
            .iter()
            .any(|&(head, latch)| (head..=latch).contains(&pc))
    }

    /// `looped` at the instruction being emitted.
    pub(in crate::aot::residual) fn holds_headers(&self) -> bool {
        self.looped(self.at)
    }

    /// Whether going from `from` (`None` at the entry) to `to` enters loops from straight code: from inside any loop the
    /// header variables already hold, so an inner loop's entry loads nothing.
    pub(in crate::aot::residual) fn enters_loop(&self, from: Option<usize>, to: usize) -> bool {
        self.looped(to) && !from.is_some_and(|from| self.looped(from))
    }

    /// Whether a register of `kind` holds a growing array (or a union of them, all growing): its header (length and
    /// values pointer) is kept in variables, defined where the register is written and reloaded after a call.
    pub(in crate::aot::residual) fn header(&self, kind: &Val) -> bool {
        match kind {
            Val::Array(function, pc) => self.grown.contains(&(*function, *pc)),
            Val::Arrays(sites) => sites.get().iter().all(|site| self.grown.contains(site)),
            _ => false,
        }
    }

    pub(in crate::aot::residual) fn get(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        key: Key,
    ) -> Variable {
        let pointer = self.pointer;
        *self.map.entry(key).or_insert_with(|| {
            let ty = match key {
                Key::Numeric(_, rank) | Key::Piece(_, _, rank) => rank_type(rank),
                Key::Boolean(_) => types::I8,
                Key::Element(_, _, rank) if rank != POINTER_ELEMENT => rank_type(rank),
                Key::Element(..) => pointer,
                Key::Argument(_, rank) if rank != POINTER_ELEMENT => rank_type(rank),
                Key::Argument(..) => pointer,
                Key::ArgumentBytes(_) | Key::ArgumentLength(_) => pointer,
                Key::GrownLength(_) => types::I32,
                Key::GrownValues(_) => pointer,
                Key::Bytes(_)
                | Key::Length(_)
                | Key::PieceBytes(..)
                | Key::PieceLength(..)
                | Key::Pointer(_)
                | Key::This
                | Key::Field(_)
                | Key::Mark(_)
                | Key::Environment
                | Key::Record => pointer,
            };
            builder.declare_var(ty)
        })
    }
}
