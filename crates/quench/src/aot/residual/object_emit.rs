//! Objects of methods, booleans and array literals in a residual function (`emit`): a method
//! is a Static closure of the class's prototype, so its call is a direct call with the receiver
//! as `this`; a comparison's value is a byte; an array literal is its words, each read at the
//! index the build fixes (`ops::static_index`) with no bounds test.
use super::emit::{Emitter, Held};
use super::heap::{FIELD_BYTES, GROWN_CAPACITY, GROWN_VALUES, GROWN_WORDS, INLINE_VALUES};
use super::kinds::{self, RANK_INT32, RANK_NUMBER, RANK_OPTIONAL, Val};
use super::lower::{Edge, Key};
use super::ops;
use super::trails;
use quench_layers::engine::closed::{self, ClosedPlans, ElementAt, ElementWrite, Rep};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{Constant, RegisterWindow, WideInstruction};
use quench_runtime::staged::{Allocation, sealed};

mod arrays;
mod elements;
mod keys;
mod literals;
mod stores;

/// The alignment of an object in a frame slot as a power of two: a word, its fields' unit.
const WORD_ALIGN_SHIFT: u8 = 3;

impl Emitter<'_, '_> {
    /// `bytes` for the object the instruction at `pc` builds. A function that owns its objects
    /// (`regions::mark_regions`: none outlives its return) and builds this one at most once per
    /// entry keeps it in its frame (lifetime = the activation, no arena call), whose address is
    /// one `lea` at each use rather than a register held across calls; others take the arena. The caller writes the
    /// first `written` words at once (`arena_object`).
    pub(super) fn allocate(&mut self, pc: usize, bytes: usize, written: usize) -> ir::Value {
        if self.kinds.region && self.built_once(pc) {
            let slot = self.b.create_sized_stack_slot(ir::StackSlotData::new(
                ir::StackSlotKind::ExplicitSlot,
                bytes as u32,
                WORD_ALIGN_SHIFT,
            ));
            self.b
                .declare_slot_needs_stack_map(slot, bytes.div_ceil(FIELD_BYTES) as u32);
            return code::slot_address(self.b, self.module.pointer, slot);
        }
        self.arena_object(bytes, written)
    }

    /// `bytes` of arena memory for a new object: the bump row with the class its static size takes, where neither
    /// arena must grow (`arena::quench_arena_bump`), else the allocating row, which may collect. The class is the
    /// size's fact, read when the site compiles, so the run neither computes it nor enters the collecting stub. The
    /// caller writes the first `written` words before anything reads the object; the site zeroes the rest of a cell.
    pub(super) fn arena_object(&mut self, bytes: usize, written: usize) -> ir::Value {
        let pointer = self.module.pointer;
        // A function whose objects die when it returns has its region open (`regions::mark_regions`): its objects
        // bump the region arena, which never fails or collects (`arena::quench_region_allocate`).
        if self.kinds.region {
            let size = code::constant(self.b, pointer, bytes.next_multiple_of(FIELD_BYTES) as i64);
            return self.edge_call(Edge::RegionAllocate, &[size])[0];
        }
        let Some(class) = super::host::allocation_class(bytes) else {
            let size = code::constant(self.b, pointer, bytes as i64);
            return self.edge_call(Edge::ArenaAllocate, &[size])[0];
        };
        // The bump row takes the class's whole cell and zeroes none of it: the marking reads every word of a cell, so
        // the site writes each its caller does not, their count the class's fact (`host::cell_bytes`).
        let cell = super::host::cell_bytes(class);
        let size = code::constant(self.b, pointer, cell as i64);
        let class = code::constant(self.b, pointer, class as i64);
        let bumped = self.edge_call(Edge::ArenaBump, &[size, class])[0];
        self.bump_or_grow(bumped, bytes, cell, written)
    }

    /// The object the bump row gave, `bumped`, where the arena had room for it (its cell's words from `written` on
    /// zeroed), else the object the allocating row makes of `bytes`.
    fn bump_or_grow(
        &mut self,
        bumped: ir::Value,
        bytes: usize,
        cell: usize,
        written: usize,
    ) -> ir::Value {
        let pointer = self.module.pointer;
        let (have, grow, done) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        let object = self.b.append_block_param(done, pointer);
        code::branch(self.b, bumped, have, grow);
        self.b.switch_to_block(have);
        let zero = code::constant(self.b, pointer, 0);
        for word in written..cell / FIELD_BYTES {
            closed::field_write(
                self.b,
                bumped,
                sealed::Place::word(word, sealed::Held::Word),
                zero,
            );
        }
        code::jump(self.b, done, &[bumped]);
        self.b.switch_to_block(grow);
        let size = code::constant(self.b, pointer, bytes as i64);
        let grown = self.edge_call(Edge::ArenaAllocate, &[size])[0];
        code::jump(self.b, done, &[grown]);
        self.b.switch_to_block(done);
        object
    }

    /// Whether no path from the instruction at `pc` comes back to it.
    fn built_once(&self, pc: usize) -> bool {
        let code = self.module.analysis.bodies.code(self.index);
        let (mut seen, mut work) = (BitSet::new(code.len()), vec![pc]);
        while let Some(at) = work.pop() {
            let mut next = Vec::new();
            quench_runtime::bytecode::for_each_instruction_successor(at, code[at], |to| {
                next.push(to)
            });
            for to in next.into_iter().filter(|to| *to < code.len()) {
                if to == pc {
                    return false;
                }
                if seen.insert(to) {
                    work.push(to);
                }
            }
        }
        true
    }

    /// A call of a known closure, the receiver register `receiver` its `this`: an object's address
    /// where the callee reads an object `this`.
    pub(super) fn call_method(
        &mut self,
        state: &[Val],
        function: u32,
        environment: Option<ir::Value>,
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let this = self.receiver_word(state, receiver);
        self.call_function(state, function, environment, this, window)
    }

    /// The object word register `receiver` holds as a call's `this`; `None` where its kind is no object.
    pub(super) fn receiver_word(&mut self, state: &[Val], receiver: u16) -> Option<ir::Value> {
        match kinds::register(state, receiver) {
            Ok(kind) if kind.is_pointer() => match self.read(usize::from(receiver), &kind) {
                Held::Pointer(value) => Some(value),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The place of a word of `kind` at byte `offset`: the representation its kind names.
pub(super) fn place(offset: usize, kind: &Val) -> Result<sealed::Place, String> {
    let held = match kind.held_rank() {
        Some(kinds::RANK_INT32) => sealed::Held::Int32,
        // An int32-or-absent value is a word: its int32 sign-extended, or `closed_code::ABSENT_INT32`.
        Some(kinds::RANK_OPTIONAL) => sealed::Held::Word,
        Some(_) => sealed::Held::Float64,
        None if kind.is_pointer() => sealed::Held::Word,
        None if *kind == Val::Boolean => sealed::Held::Byte,
        None => return Err(format!("a word of {kind:?}")),
    };
    Ok(sealed::Place {
        offset: offset as i32,
        held,
    })
}
