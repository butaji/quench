//! The storage of the objects and arrays a residual function builds: a frame slot where the function owns the object and
//! builds it once per entry, else an arena cell taken in line or by the allocating row (`arena_object`).
use super::super::emit::Emitter;
use super::super::heap::{FIELD_BYTES, GROWN_CAPACITY, GROWN_VALUES, GROWN_WORDS, INLINE_VALUES};
use super::super::host;
use super::super::lower::{self, Edge};
use quench_layers::engine::closed::{self};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::staged::sealed;

/// The alignment of an object in a frame slot as a power of two: a word, its fields' unit.
const WORD_ALIGN_SHIFT: u8 = 3;

impl Emitter<'_, '_> {
    /// `bytes` for the object the instruction at `pc` builds. A function that owns its objects
    /// (`regions::mark_regions`: none outlives its return) and builds this one at most once per
    /// entry keeps it in its frame (lifetime = the activation, no arena call), whose address is
    /// one `lea` at each use rather than a register held across calls; others take the arena. The caller writes the
    /// words `written` holds before anything reads the object (`arena_object`).
    pub(in crate::aot::residual) fn allocate(
        &mut self,
        pc: usize,
        bytes: usize,
        written: impl Fn(usize) -> bool,
    ) -> ir::Value {
        if self.kinds.regions.dies_at_return && self.built_once(pc) {
            return self.frame_object(bytes);
        }
        self.arena_object(bytes, written)
    }

    /// `bytes` of the frame for an object that dies with the activation: unzeroed, its words read by the marking,
    /// which scans every frame (`collector::Heap::mark_stack`).
    pub(in crate::aot::residual) fn frame_object(&mut self, bytes: usize) -> ir::Value {
        let slot = self.b.create_sized_stack_slot(ir::StackSlotData::new(
            ir::StackSlotKind::ExplicitSlot,
            bytes as u32,
            WORD_ALIGN_SHIFT,
        ));
        code::slot_address(self.b, self.module.pointer, slot)
    }

    /// Zeroes the words of the first `words` of `object` that `written` does not hold, which the marking reads.
    pub(in crate::aot::residual) fn zero_unwritten(
        &mut self,
        object: ir::Value,
        words: usize,
        written: impl Fn(usize) -> bool,
    ) {
        let zero = code::constant(self.b, self.module.pointer, 0);
        for word in (0..words).filter(|word| !written(*word)) {
            closed::field_write(
                self.b,
                object,
                sealed::Place::word(word, sealed::Held::Word),
                zero,
            );
        }
    }

    /// `bytes` of arena memory for a new object: the next cell of the class its static size takes, taken in line from
    /// the bump record where no region is open and the class's run has one (`closed::cell_next`), else the allocating
    /// row, which may collect and is the site's one call, on its cold way. The class is the size's fact, read when the
    /// site compiles. The caller writes the words `written` holds before anything reads the object; a cell taken in
    /// line is not zeroed, and the marking reads every word of it, so the site zeroes the rest (`host::cell_bytes`).
    pub(in crate::aot::residual) fn arena_object(
        &mut self,
        bytes: usize,
        written: impl Fn(usize) -> bool,
    ) -> ir::Value {
        let pointer = self.module.pointer;
        // A function whose objects die when it returns has its region open (`regions::mark_regions`): its objects
        // bump the region arena, which never fails or collects (`arena::quench_region_allocate`).
        if self.kinds.regions.function {
            let size = code::constant(self.b, pointer, bytes.next_multiple_of(FIELD_BYTES) as i64);
            return self.edge_call(Edge::RegionAllocate, &[size])[0];
        }
        // A site that runs once per program (the entry's, outside its loops) calls the allocating row: a fast path in
        // line would run once, and costs the build its code.
        let once = self
            .repeated
            .as_ref()
            .is_some_and(|repeated| !repeated.contains(self.at));
        let Some(class) = host::allocation_class(bytes).filter(|_| !once) else {
            let size = code::constant(self.b, pointer, bytes as i64);
            return self.edge_call(Edge::ArenaAllocate, &[size])[0];
        };
        self.class_cell(class, bytes, written)
    }

    /// A new object's cell of the collected heap's class `class` (`bytes` of it the object's): taken in line where it
    /// may be, its words `written` does not hold zeroed, else the allocating row's, zeroed already (`arena_object`).
    fn class_cell(
        &mut self,
        class: usize,
        bytes: usize,
        written: impl Fn(usize) -> bool,
    ) -> ir::Value {
        let pointer = self.module.pointer;
        let cell = host::cell_bytes(class);
        let (record, run) = (self.bump_record(), host::cell_run(class));
        let (next, room) = closed::cell_next(self.b, record, run);
        let (take, grow, done) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        let object = self.b.append_block_param(done, pointer);
        code::branch(self.b, room, take, grow);
        self.b.set_cold_block(grow);
        self.b.switch_to_block(take);
        closed::cell_bump(self.b, record, run, (next, cell as u64));
        self.zero_unwritten(next, cell / FIELD_BYTES, written);
        code::jump(self.b, done, &[next]);
        self.b.switch_to_block(grow);
        let size = code::constant(self.b, pointer, bytes as i64);
        let grown = self.edge_call(Edge::ArenaAllocate, &[size])[0];
        code::jump(self.b, done, &[grown]);
        self.b.switch_to_block(done);
        object
    }

    /// The address of the bump record (`host::BUMP_SYMBOL`), the support symbol imported past the edge rows.
    pub(in crate::aot::residual) fn bump_record(&mut self) -> ir::Value {
        let name = self
            .b
            .func
            .declare_imported_user_function(ir::UserExternalName::new(
                quench_layers::engine::NATIVE_FUNCTION_NAMESPACE,
                lower::BUMP_IMPORT,
            ));
        let symbol = self.b.create_global_value(ir::GlobalValueData::Symbol {
            name: ir::ExternalName::user(name),
            offset: ir::Imm64::new(0),
            colocated: true,
            tls: false,
        });
        code::data_address(self.b, self.module.pointer, symbol)
    }

    /// The array the literal or construction at `pc` builds with `length` elements: a growing array is its record
    /// (length, values' address, capacity), empty, which the push edge grows; any other its words.
    pub(in crate::aot::residual) fn array_at(&mut self, pc: usize, length: usize) -> ir::Value {
        if self
            .module
            .analysis
            .facts
            .grown((self.index, pc as u32))
            .is_none()
        {
            return self.allocate(pc, length.max(1) * FIELD_BYTES, |_| false);
        }
        // The record holds its first values past its own words (`heap::INLINE_VALUES`): an array of a few pushes never
        // grows, and the record's one allocation is its values'. Every word is written, since a stack or region object
        // starts unzeroed and the marking reads every word of the record.
        let words = GROWN_WORDS + INLINE_VALUES;
        let allocated = self.allocate(pc, words * FIELD_BYTES, |word| word < words);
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

    /// The empty object the literal or construction at `pc` builds: an object of its site's class
    /// (`Bodies::literal_class`), allocated as a construction's is; its definitions then write its fields' places.
    pub(in crate::aot::residual) fn object_at(&mut self, pc: usize) -> Result<ir::Value, String> {
        Ok(self.object_class_at(pc)?.0)
    }

    /// The object `object_at` builds at `pc`, and its class, which a literal's key fields are written in.
    pub(in crate::aot::residual) fn object_class_at(
        &mut self,
        pc: usize,
    ) -> Result<(ir::Value, u32), String> {
        let class = self.literal_class_at(pc)?;
        Ok((self.allocate_of(pc, class, &[]), class))
    }

    /// The class of the object literal or table at `pc` (`Bodies::literal_class`).
    pub(in crate::aot::residual) fn literal_class_at(&self, pc: usize) -> Result<u32, String> {
        self.module
            .analysis
            .bodies
            .literal_class(self.index, pc)
            .ok_or_else(|| "an object literal at no site".into())
    }

    /// An object of `class` allocated at `pc`, whose words the class's tag does not write and `stored` does not
    /// name left as the allocation holds them: the fields `stored` names are stored before anything reads them.
    pub(in crate::aot::residual) fn allocate_of(
        &mut self,
        pc: usize,
        class: u32,
        stored: &[usize],
    ) -> ir::Value {
        let tagged = self.tagged(class);
        let allocated = self.allocate(pc, self.module.analysis.object_bytes(class), |word| {
            tagged(word) || stored.contains(&word)
        });
        self.tag(allocated, class);
        allocated
    }
}
