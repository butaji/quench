//! Objects of methods, booleans and array literals in a residual function (`emit`): a method
//! is a Static closure of the class's prototype, so its call is a direct call with the receiver
//! as `this`; a comparison's value is a byte; an array literal is its words, each read at the
//! index the build fixes (`ops::static_index`) with no bounds test.
use super::emit::{Emitter, Held};
use super::heap::{FIELD_BYTES, GROWN_CAPACITY, GROWN_VALUES, GROWN_WORDS, INLINE_VALUES};
use super::kinds::{self, Val, RANK_INT32, RANK_NUMBER, RANK_OPTIONAL};
use super::lower::Edge;
use quench_layers::engine::closed::{self, ClosedPlans};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{RegisterWindow, WideInstruction};
use quench_runtime::staged::{sealed, Allocation};

#[path = "object_emit/constants.rs"]
mod constants;
#[path = "object_emit/literals.rs"]
mod literals;
#[path = "object_emit/reads.rs"]
mod reads;
#[path = "object_emit/stores.rs"]
mod stores;
#[path = "object_emit/tested_reads.rs"]
mod tested_reads;

/// The alignment of an object in a frame slot as a power of two: a word, its fields' unit.
const WORD_ALIGN_SHIFT: u8 = 3;

impl Emitter<'_, '_> {
    /// `process.argv[index]`: the edge row's bytes and length.
    fn argument(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let (Held::Number(index, rank), _) = self.operand(state, instruction.operand_c())? else {
            return Err("an argument index that is no number".into());
        };
        let index = self.widen(index, rank, RANK_NUMBER);
        let pointer = self.module.pointer;
        let length_at = self.length_slot();
        let entry = self.module.entry_path.clone();
        let entry_length = code::constant(self.b, pointer, entry.len() as i64);
        let entry = self.data.address(self.b, entry, pointer);
        let bytes = self.edge_call(Edge::Argument, &[index, length_at, entry, entry_length])[0];
        let length = code::slot_word(self.b, pointer, length_at);
        Ok(Held::Bytes(bytes, length))
    }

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
        self.bump_object(bytes, class, written)
    }

    /// The object of `bytes` the bump row of size class `class` takes. The bump row takes the class's whole cell and
    /// zeroes none of it: the marking reads every word of a cell, so the site writes each its caller does not, their
    /// count the class's fact (`host::cell_bytes`); where the arena must grow, the allocating row takes its place.
    fn bump_object(&mut self, bytes: usize, class: usize, written: usize) -> ir::Value {
        let pointer = self.module.pointer;
        let cell = super::host::cell_bytes(class);
        let size = code::constant(self.b, pointer, cell as i64);
        let class = code::constant(self.b, pointer, class as i64);
        let bumped = self.edge_call(Edge::ArenaBump, &[size, class])[0];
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

    /// The array the literal or construction at `pc` builds with `length` elements: a growing array is its record
    /// (length, values' address, capacity), empty, which the push edge grows; any other its words.
    pub(super) fn array_at(&mut self, pc: usize, length: usize) -> ir::Value {
        if self
            .module
            .analysis
            .facts
            .grown((self.index, pc as u32))
            .is_none()
        {
            return self.allocate(pc, length.max(1) * FIELD_BYTES, 0);
        }
        // The record holds its first values past its own words (`heap::INLINE_VALUES`): an array of a few pushes never
        // grows, and the record's one allocation is its values'. Every word is written, since a stack or region object
        // starts unzeroed and the marking reads every word of the record.
        let words = GROWN_WORDS + INLINE_VALUES;
        let allocated = self.allocate(pc, words * FIELD_BYTES, words);
        let pointer = self.module.pointer;
        let zero = code::constant(self.b, pointer, 0);
        let values = code::offset(self.b, allocated, (GROWN_WORDS * FIELD_BYTES) as i64);
        let capacity = code::constant(self.b, pointer, INLINE_VALUES as i64);
        for word in 0..words {
            let value = match word {
                GROWN_VALUES => values,
                GROWN_CAPACITY => capacity,
                _ => zero,
            };
            closed::field_write(
                self.b,
                allocated,
                sealed::Place::word(word, sealed::Held::Word),
                value,
            );
        }
        allocated
    }

    /// The growing array `new Array(n)` at `pc` builds for an `n` known only at run time: its record, then `n + 1`
    /// holes through the growth edge (`Edge::ArrayReserve`, which holds an index at `n`), then its length word
    /// takes `n`, so the extra hole is past the length. `n` is the int32 in `length`.
    pub(super) fn ranged_holes(&mut self, pc: usize, length: Held) -> Result<ir::Value, String> {
        let Held::Number(length, RANK_INT32) = length else {
            return Err("a ranged array of no int32 length".into());
        };
        let allocated = self.array_at(pc, 0);
        let key = code::sign_extended(self.b, length);
        let element = self.module.analysis.facts.values((self.index, pc as u32));
        let absent = self.hole_word(&element)?;
        self.edge_call(Edge::ArrayReserve, &[allocated, key, absent]);
        let length_place = sealed::Place::word(super::heap::GROWN_LENGTH, sealed::Held::Int32);
        closed::field_write(self.b, allocated, length_place, length);
        Ok(allocated)
    }

    pub(super) fn holes(&mut self, pc: usize) -> Result<ir::Value, String> {
        let site = (self.index, pc as u32);
        let analysis = &self.module.analysis;
        let length = super::heap::literal_length(&analysis.bodies, &analysis.facts, site)
            .ok_or("an array construction of no length")?;
        // Every word in the kind of all elements, which an indexed read or store takes (`Facts::values`).
        let element = analysis.facts.values(site);
        let allocated = self.array_at(pc, length);
        // `new Array()` has no hole: an empty literal, which the push edge grows where it is pushed.
        if length == 0 {
            return Ok(allocated);
        }
        let hole = match &element {
            kind if kind.whole() || *kind == Val::Unset => return Ok(allocated),
            kind if kind.is_pointer() => code::constant(
                self.b,
                self.module.pointer,
                super::register_emit::UNDEFINED_WORD,
            ),
            Val::Optional(..) => code::constant(self.b, ir::types::I64, code::ABSENT_INT32),
            Val::NumberOptional(_) => code::number(self.b, f64::NAN),
            kind => return Err(format!("a hole of an array of {kind:?}")),
        };
        for index in 0..length {
            closed::element_write(
                self.b,
                allocated,
                place(index * FIELD_BYTES, &element)?,
                hole,
            );
        }
        Ok(allocated)
    }

    /// The empty object the literal or construction at `pc` builds: an object of its site's class
    /// (`Bodies::literal_class`), allocated as a construction's is; its definitions then write its fields' places.
    pub(super) fn object_at(&mut self, pc: usize) -> Result<ir::Value, String> {
        let class = self.object_class(pc)?;
        Ok(self.object_of(pc, class))
    }

    /// The class of the object literal or construction at `pc` (`Bodies::literal_class`).
    fn object_class(&self, pc: usize) -> Result<u32, String> {
        self.module
            .analysis
            .bodies
            .literal_class(self.index, pc)
            .ok_or_else(|| "an object literal at no site".to_owned())
    }

    /// An object of `class` built at `pc`: its words allocated as a construction's are, its tag written.
    fn object_of(&mut self, pc: usize, class: u32) -> ir::Value {
        let allocated = self.allocate(
            pc,
            self.module.analysis.object_bytes(class),
            self.tagged_words(class),
        );
        self.tag(allocated, class);
        allocated
    }

    /// The plan of an array literal's row (`closed::ClosedPlans`): the words its allocation takes (an
    /// arena block, or a stack slot where the function builds it at most once), or the sealed place and
    /// kept variable of the element a definition writes. A literal row that allocates nothing defines an element.
    pub(super) fn literal_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let Some((_, allocation)) = Allocation::decode(instruction, &[]) else {
            return self.element_write_plan(state, instruction);
        };
        match allocation {
            // A growing array is its record (length, values' address, capacity), empty: the push edge grows it.
            Allocation::Array { length, .. } => {
                Ok(allocated_plan(self.array_at(pc, length as usize)))
            }
            // An empty object literal is an object of its site's class (`Bodies::literal_class`), allocated as a
            // construction's is; its definitions then write its fields' places.
            Allocation::Empty => Ok(allocated_plan(self.object_at(pc)?)),
            Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. } => {
                self.object_literal_plan(pc, state, instruction)
            }
            // A constant array is its site's words, each element written as the program constant it holds (`constant_array`).
            Allocation::ConstArray { constant, count } => {
                Ok(allocated_plan(self.constant_array(pc, constant, count)?))
            }
            // A bound closure is its maker's record (`Facts::bound`): this function's.
            Allocation::Closure { function } if self.module.analysis.facts.bound(function) => {
                Ok(allocated_plan(self.record_of(self.index)))
            }
            Allocation::Concat { window } => self.concat_window_plan(pc, state, window),
            _ => Ok(ClosedPlans::default()),
        }
    }

    /// The plan of an indexed read of an array literal at the index the build fixes (`ops::static_index`): the
    /// variable it stays in, or its sealed word; an argument of `process.argv` is the host's (`argument_plan`).
    pub(super) fn element_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        if instruction.op().stores_element() {
            return self.element_store_plan(at, state, instruction);
        }
        match self.read_site(state, instruction)? {
            Some((site, shared)) => self.site_read_plan(at, state, instruction, site, shared),
            None => self.argument_plan(at, state, instruction),
        }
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
}

/// The plan of a row that defines the object `allocated`, which its allocation took.
fn allocated_plan(allocated: ir::Value) -> ClosedPlans {
    ClosedPlans {
        allocated: Some(allocated),
        ..ClosedPlans::default()
    }
}

/// The word a hole of an array of numeric `element` holds, which a read past it takes: an int32-or-absent's absent word
/// (`closed_code::ABSENT_INT32`), a binary64's NaN.
fn absent_word(element: &Val) -> Result<closed::Absent, String> {
    match element.held_rank() {
        Some(RANK_OPTIONAL) => Ok(closed::Absent::Word(ir::types::I64, code::ABSENT_INT32)),
        Some(RANK_NUMBER) => Ok(closed::Absent::Nan),
        _ => Err(format!("a hole of an array of {element:?}")),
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
