//! Objects of methods, booleans and array literals in a residual function (`emit`): a method
//! is a Static closure of the class's prototype, so its call is a direct call with the receiver
//! as `this`; a comparison's value is a byte; an array literal is its words, each read at the
//! index the build fixes (`ops::fixed_index`) with no bounds test.
use super::emit::{Emitter, Held};
use super::heap::{FIELD_BYTES, GROWN_CAPACITY, GROWN_VALUES, GROWN_WORDS, INLINE_VALUES};
use super::kinds::{self, RANK_INT32, RANK_NUMBER, RANK_OPTIONAL, Val};
use super::lower::{Edge, Key};
use super::ops;
use super::trails;
use quench_layers::engine::closed::{self, ClosedPlans, ElementAt, ElementWrite, Rep};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Constant, RegisterWindow, WideInstruction};
use quench_runtime::staged::machine::{MachineScalar, Relation};
use quench_runtime::staged::{Allocation, sealed};

/// The alignment of an object in a frame slot as a power of two: a word, its fields' unit.
const WORD_ALIGN_SHIFT: u8 = 3;

/// The most holes of `new Array(n)` written by one store each; past it a loop writes them (`Emitter::holes`), so code
/// grows with no constant `n`: four cache lines of stores.
const UNROLLED_HOLES: usize = 32;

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
    /// words `written` holds before anything reads the object (`arena_object`).
    pub(super) fn allocate(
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
    pub(super) fn frame_object(&mut self, bytes: usize) -> ir::Value {
        let slot = self.b.create_sized_stack_slot(ir::StackSlotData::new(
            ir::StackSlotKind::ExplicitSlot,
            bytes as u32,
            WORD_ALIGN_SHIFT,
        ));
        code::slot_address(self.b, self.module.pointer, slot)
    }

    /// Zeroes the words of the first `words` of `object` that `written` does not hold, which the marking reads.
    pub(super) fn zero_unwritten(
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
    pub(super) fn arena_object(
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
        let Some(class) = super::host::allocation_class(bytes).filter(|_| !once) else {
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
        let cell = super::host::cell_bytes(class);
        let (record, run) = (self.bump_record(), super::host::cell_run(class));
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
    pub(super) fn bump_record(&mut self) -> ir::Value {
        let name = self
            .b
            .func
            .declare_imported_user_function(ir::UserExternalName::new(
                quench_layers::engine::NATIVE_FUNCTION_NAMESPACE,
                super::lower::BUMP_IMPORT,
            ));
        let symbol = self.b.create_global_value(ir::GlobalValueData::Symbol {
            name: ir::ExternalName::user(name),
            offset: ir::Imm64::new(0),
            colocated: true,
            tls: false,
        });
        code::data_address(self.b, self.module.pointer, symbol)
    }

    /// The address of element `index` of the array literal at `site`, and the element's kind.
    fn element_at(&self, site: (u32, u32), index: usize) -> Result<(usize, Val), String> {
        let kind = self
            .module
            .analysis
            .facts
            .element(site, index)
            .cloned()
            .ok_or("an element no definition wrote")?;
        Ok((index * FIELD_BYTES, kind))
    }

    /// The constant array `MakeConstArray` builds at `pc`: its words, each element written as the program constant
    /// it holds (`heap::define_constants` joined their kinds into the site's elements), a text as its string value
    /// where a read may load it (`text_element`). The row then defines the value as the word `allocate_value` takes.
    fn constant_array(
        &mut self,
        pc: usize,
        constant: u32,
        count: u16,
    ) -> Result<ir::Value, String> {
        let site = (self.index, pc as u32);
        if let Some(shared) = self.shared_array(site, constant, count) {
            return Ok(shared);
        }
        let allocated = self.array_at(pc, usize::from(count));
        // An indexed read the build does not hold the key of reads the join of every element (`Facts::values`).
        let joined = self.module.analysis.facts.values(site);
        for index in 0..usize::from(count) {
            let (offset, element) = self.element_at(site, index)?;
            if matches!(element, Val::Text(_)) {
                self.text_element(allocated, offset, &element, &joined)?;
                continue;
            }
            let held = self.constant_held(constant as usize + index)?;
            let word = match (held, element.held_rank()) {
                (Held::Number(value, from), Some(rank)) => self.widen(value, from, rank),
                (Held::Boolean(byte), None) if element == Val::Boolean => byte,
                (Held::Pointer(value), None) if element.is_pointer() => value,
                _ => return Err(format!("a constant of an element of {element:?}")),
            };
            closed::element_write(self.b, allocated, place(offset, &element)?, word);
        }
        Ok(allocated)
    }

    /// Writes the text `element` at `offset` of the constant array `allocated` where the join of its elements `joined`
    /// is a string value a read at a key the build does not hold loads: its string value's read-only data. Where the
    /// join is the text itself, every read folds to it, and no word is written.
    fn text_element(
        &mut self,
        allocated: ir::Value,
        offset: usize,
        element: &Val,
        joined: &Val,
    ) -> Result<(), String> {
        if joined.whole() {
            return Ok(());
        }
        let string = super::print::string(self, Held::Known, element)?;
        closed::element_write(self.b, allocated, place(offset, joined)?, string);
        Ok(())
    }

    /// The one read-only record every evaluation of the constant array at `site` is (`heap::Facts::shared`): its
    /// words as `constant_array` writes them, laid out at build time. `None` where its arrays are values apart, or an
    /// element is held as a word of its own (an int32-or-absent one).
    fn shared_array(&mut self, site: (u32, u32), constant: u32, count: u16) -> Option<ir::Value> {
        let facts = &self.module.analysis.facts;
        if !facts.shared(site) {
            return None;
        }
        let mut bytes = Vec::with_capacity(usize::from(count) * FIELD_BYTES);
        for index in 0..usize::from(count) {
            let element = facts.element(site, index)?;
            let word: u64 = match (
                self.module
                    .program
                    .constants
                    .get(constant as usize + index)?,
                element.held_rank(),
            ) {
                (Constant::Number(number), Some(RANK_INT32)) if kinds::is_int32(*number) => {
                    *number as i32 as i64 as u64
                }
                (Constant::Number(number), Some(RANK_NUMBER)) => number.to_bits(),
                (Constant::Boolean(value), None) if *element == Val::Boolean => u64::from(*value),
                (Constant::Null, None) if element.is_pointer() => 0,
                _ => return None,
            };
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        let pointer = self.module.pointer;
        Some(self.data.words(self.b, bytes, pointer))
    }

    /// The value of program constant `index` as its element holds it: an int32 or binary64 Number, a boolean's byte,
    /// or `null`'s word.
    fn constant_held(&mut self, index: usize) -> Result<Held, String> {
        let program = self.module.program;
        let pointer = self.module.pointer;
        Ok(match program.constants.get(index) {
            Some(Constant::Number(number)) if kinds::is_int32(*number) => Held::Number(
                code::constant(self.b, ir::types::I32, *number as i64),
                RANK_INT32,
            ),
            Some(Constant::Number(number)) => {
                Held::Number(code::number(self.b, *number), RANK_NUMBER)
            }
            Some(Constant::Boolean(value)) => {
                Held::Boolean(code::constant(self.b, ir::types::I8, i64::from(*value)))
            }
            Some(Constant::Null) => Held::Pointer(code::constant(self.b, pointer, 0)),
            _ => return Err(format!("a constant array of constant {index}")),
        })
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

    /// The word a hole of a growing array of `element` holds, which `Edge::ArrayReserve` fills the holes it grows with:
    /// `undefined` among objects (`register_emit::UNDEFINED_WORD`), the absent word of an int32-or-absent
    /// (`Val::Optional`, `closed_code::ABSENT_INT32`), the NaN of a binary64 `undefined` (`Val::NumberOptional`).
    fn hole_word(&mut self, element: &Val) -> Result<ir::Value, String> {
        let bits = match element {
            kind if kind.is_pointer() => super::register_emit::UNDEFINED_WORD,
            Val::Optional(..) => code::ABSENT_INT32,
            Val::NumberOptional(_) => f64::NAN.to_bits() as i64,
            kind => return Err(format!("a hole of a growing array of {kind:?}")),
        };
        Ok(code::constant(self.b, ir::types::I64, bits))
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
        self.edge_call(Edge::ArrayReserve, &[allocated, key, absent, absent]);
        let length_place = sealed::Place::word(super::heap::GROWN_LENGTH, sealed::Held::Int32);
        closed::field_write(self.b, allocated, length_place, length);
        Ok(allocated)
    }

    /// The array `new Array(n)` at `pc` builds: `n` words (`heap::literal_length`), each hole `undefined` as its
    /// elements' kind holds it (`register_emit::UNDEFINED_WORD` among objects, `Val::Nullish`; an int32's NaN,
    /// `Val::NumberOptional`; an int32's absent word, `Val::Optional`); elements no store
    /// fills hold no word. Past `UNROLLED_HOLES` a loop writes them, which C's `memset` of a large array is.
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
        if length <= UNROLLED_HOLES {
            for index in 0..length {
                closed::element_write(
                    self.b,
                    allocated,
                    place(index * FIELD_BYTES, &element)?,
                    hole,
                );
            }
        } else {
            self.fill_words(allocated, length, place(0, &element)?, hole);
        }
        Ok(allocated)
    }

    /// Writes `value` to each of the `count` words from `base`, through `slot` (the place of word 0), by a loop.
    fn fill_words(&mut self, base: ir::Value, count: usize, slot: sealed::Place, value: ir::Value) {
        let pointer = self.module.pointer;
        let end = code::offset(self.b, base, (count * FIELD_BYTES) as i64);
        let (body, done) = (self.b.create_block(), self.b.create_block());
        let at = self.b.append_block_param(body, pointer);
        code::jump(self.b, body, &[base]);
        self.b.switch_to_block(body);
        closed::element_write(self.b, at, slot, value);
        let next = code::offset(self.b, at, FIELD_BYTES as i64);
        let more = code::scalar_machine(self.b).raw_compare(Relation::UnsignedLess, next, end);
        code::branch_with(self.b, more, (body, &[next]), done);
        self.b.switch_to_block(done);
    }

    /// The empty object the literal or construction at `pc` builds: an object of its site's class
    /// (`Bodies::literal_class`), allocated as a construction's is; its definitions then write its fields' places.
    pub(super) fn object_at(&mut self, pc: usize) -> Result<ir::Value, String> {
        let class = self
            .module
            .analysis
            .bodies
            .literal_class(self.index, pc)
            .ok_or("an object literal at no site")?;
        let allocated = self.allocate(
            pc,
            self.module.analysis.object_bytes(class),
            self.tagged(class),
        );
        self.tag(allocated, class);
        Ok(allocated)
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
        match Allocation::decode(instruction, &[]) {
            // A growing array is its record (length, values' address, capacity), empty: the push edge grows it.
            Some((_, Allocation::Array { length, .. })) => {
                return Ok(ClosedPlans {
                    allocated: Some(self.array_at(pc, length as usize)),
                    ..ClosedPlans::default()
                });
            }
            // An empty object literal is an object of its site's class (`Bodies::literal_class`), allocated as a
            // construction's is; its definitions then write its fields' places.
            Some((_, Allocation::Empty)) => {
                return Ok(ClosedPlans {
                    allocated: Some(self.object_at(pc)?),
                    ..ClosedPlans::default()
                });
            }
            // An object literal of keys is an object of its site's class, each key's value written to its field's
            // place as a store would write it, but a default a callee overwrites first (`Bodies::overwritten`).
            Some((_, Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. })) => {
                let class = self
                    .module
                    .analysis
                    .bodies
                    .literal_class(self.index, pc)
                    .ok_or("an object literal at no site")?;
                let allocated = self.allocate(
                    pc,
                    self.module.analysis.object_bytes(class),
                    self.tagged(class),
                );
                self.tag(allocated, class);
                let (site, values) =
                    super::heap::object_literal(instruction).ok_or("no object literal")?;
                let atoms = self
                    .module
                    .program
                    .object_site_atoms(site)
                    .ok_or("an object literal of no shape")?;
                let overwritten = |atom: &u32| {
                    self.module
                        .analysis
                        .bodies
                        .overwritten(self.index, site, *atom)
                };
                let live: Vec<(u32, u16)> = atoms
                    .iter()
                    .zip(values)
                    .filter(|(atom, _)| !overwritten(atom))
                    .map(|(atom, register)| (*atom, register))
                    .collect();
                for (atom, register) in live {
                    self.literal_field(state, allocated, class, atom, register)?;
                }
                return Ok(ClosedPlans {
                    allocated: Some(allocated),
                    ..ClosedPlans::default()
                });
            }
            // A constant array is its site's words, each element written as the program constant it holds (`constant_array`).
            Some((_, Allocation::ConstArray { constant, count })) => {
                let allocated = self.constant_array(pc, constant, count)?;
                return Ok(ClosedPlans {
                    allocated: Some(allocated),
                    ..ClosedPlans::default()
                });
            }
            // A bound closure is its maker's record (`Facts::bound`): this function's.
            Some((_, Allocation::Closure { function }))
                if self.module.analysis.facts.bound(function) =>
            {
                let record = self.record_of(self.index);
                return Ok(ClosedPlans {
                    allocated: Some(record),
                    ..ClosedPlans::default()
                });
            }
            // A concatenation the build holds as Static pieces (`Val::Concat`): each part's value captured as its
            // piece, as a `+`'s operands are (`Emitter::concat_plan`).
            Some((_, Allocation::Concat { window })) => {
                for at in 0..window.count {
                    let register = window.base + at;
                    let kind = kinds::register(state, register)?;
                    let held = self.read(usize::from(register), &kind);
                    self.capture(pc as u32, at as u8, held, &kind);
                }
                let placeholder = code::constant(self.b, self.module.pointer, 0);
                return Ok(ClosedPlans {
                    host: Some((placeholder, Rep::Static)),
                    ..ClosedPlans::default()
                });
            }
            // A literal whose matcher reads its `lastIndex` starts a new object of 0 (`regexp_edges`).
            Some((_, Allocation::RegExp { site, .. })) => {
                self.regexp_evaluated(site)?;
                return Ok(ClosedPlans::default());
            }
            Some(_) => return Ok(ClosedPlans::default()),
            None => {}
        }
        let Val::Array(function, at) = kinds::register(state, instruction.register_b())? else {
            return Err("an element of no array".into());
        };
        // A growing literal's elements are pushed in order onto its record (`heap::define_element`).
        if self.module.analysis.facts.grown((function, at)).is_some() {
            self.push_register(
                state,
                (function, at),
                instruction.register_b(),
                instruction.register_a(),
            )?;
            return Ok(ClosedPlans::default());
        }
        let (offset, element) = self.element_at((function, at), instruction.imm() as usize)?;
        let kind = kinds::register(state, instruction.register_a())?;
        // An element the build holds whole has no word to write (`element_plan` reads it as no load).
        if element.whole() {
            return Ok(ClosedPlans::default());
        }
        let widen = match (kind.held_rank(), element.held_rank()) {
            (Some(from), Some(to)) if from == to => false,
            // An int32 widens to the element's word (`closed::widened`).
            (Some(RANK_INT32), Some(_)) => true,
            (None, None) if kind.is_pointer() && element.is_pointer() => false,
            _ => return Err(format!("an element of {kind:?} in an array of {element:?}")),
        };
        let kept = self
            .element_key((function, at), instruction.imm() as usize, &element)
            .map(|key| self.vars.get(self.b, key));
        Ok(ClosedPlans {
            element_write: Some(ElementWrite {
                place: place(offset, &element)?,
                widen,
                kept,
            }),
            ..ClosedPlans::default()
        })
    }

    /// Writes the value of an object literal's key `atom`, held in `register`, into its field of `class` in the
    /// allocated object, as a store would write it. A field that holds its value whole takes no write.
    fn literal_field(
        &mut self,
        state: &[Val],
        allocated: ir::Value,
        class: u32,
        atom: u32,
        register: u16,
    ) -> Result<(), String> {
        let (offset, field) = self.field_of(&Val::Object(class), atom)?;
        if field.whole() {
            return Ok(());
        }
        let place = property_place(offset, &field, atom)?;
        let kind = kinds::register(state, register)?;
        let held = match kind {
            Val::Null => Held::Pointer(code::constant(self.b, self.module.pointer, 0)),
            _ => self.read(usize::from(register), &kind),
        };
        let held = self.conform(held, &kind, &field)?;
        let word = match (held, field.held_rank()) {
            (Held::Number(value, from), Some(rank)) => self.widen(value, from, rank),
            (Held::Pointer(value), None) if field.is_pointer() => value,
            (Held::Boolean(byte), None) if field == Val::Boolean => byte,
            _ => return Err(format!("a literal's {kind:?} in a field of {field:?}")),
        };
        closed::field_write(self.b, allocated, place, word);
        Ok(())
    }

    /// The variable an element of the array literal at `site` stays in, where this function builds
    /// the literal at most once per entry: residual arrays are never written after their
    /// definitions, so a read of the element is the value defined (Static binding), no load.
    fn element_key(&self, site: (u32, u32), index: usize, element: &Val) -> Option<Key> {
        let rank = element.held_rank().or_else(|| {
            element
                .is_pointer()
                .then_some(super::lower::POINTER_ELEMENT)
        })?;
        (site.0 == self.index
            && self.built_once(site.1 as usize)
            && !self.module.analysis.facts.stored(site))
        .then_some(Key::Element(site.1, index, rank))
    }

    /// An element at a key a comparison bounded, of a fixed literal or a growing array's values (`through`): at the
    /// key's own index, or past the register the key is a constant from (`offset_key`), its words folded into the read.
    fn indexed_at(
        &self,
        at: usize,
        instruction: WideInstruction,
        element: sealed::Place,
        through: Option<ir::Value>,
    ) -> ElementAt {
        let Some((key, constant)) = instruction
            .operand_c()
            .register_index()
            .and_then(|key| self.offset_key(at, key))
        else {
            return Self::at_key(element, through);
        };
        let words = i32::try_from(FIELD_BYTES).unwrap_or(i32::MAX);
        match constant
            .checked_mul(words)
            .and_then(|bytes| element.offset.checked_add(bytes))
        {
            Some(offset) => ElementAt::Offset {
                element: sealed::Place { offset, ..element },
                key,
                through,
            },
            None => Self::at_key(element, through),
        }
    }

    /// The element at the read's own key: of a growing array's values (`through`), else of the literal's words.
    fn at_key(element: sealed::Place, through: Option<ir::Value>) -> ElementAt {
        match through {
            Some(values) => ElementAt::Through { values, element },
            None => ElementAt::Indexed(element),
        }
    }

    /// The variable the element an indexed read of the literal at `site` names stays in (`element_key`), where the
    /// build fixes the index (`ops::fixed_index`); `None` where it does not, or the element has no variable.
    fn held_element(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
        site: (u32, u32),
    ) -> Result<Option<ElementAt>, String> {
        let Some(index) = ops::fixed_index(&self.context(), state, instruction.operand_c(), site)
        else {
            return Ok(None);
        };
        let Ok((_, element)) = self.element_at(site, index) else {
            return Ok(None);
        };
        let Some(key) = self.element_key(site, index, &element) else {
            return Ok(None);
        };
        let var = self.vars.get(self.b, key);
        let rep = super::register_emit::rep_of(match element.held_rank() {
            Some(rank) => Held::Number(self.b.use_var(var), rank),
            None => Held::Pointer(self.b.use_var(var)),
        });
        Ok(Some(ElementAt::Known(
            rep.0.ok_or("an element of no word")?,
            rep.1,
        )))
    }

    /// Whether no path from the instruction at `pc` comes back to it.
    fn built_once(&self, pc: usize) -> bool {
        let code = self.module.analysis.bodies.code(self.index);
        let (mut seen, mut work) = (vec![false; code.len()], vec![pc]);
        while let Some(at) = work.pop() {
            let mut next = Vec::new();
            quench_runtime::bytecode::for_each_instruction_successor(at, code[at], |to| {
                next.push(to)
            });
            for to in next.into_iter().filter(|to| *to < code.len()) {
                if to == pc {
                    return false;
                }
                if !std::mem::replace(&mut seen[to], true) {
                    work.push(to);
                }
            }
        }
        true
    }

    /// The plan of an indexed read of an array literal at the index the build fixes (`ops::fixed_index`): the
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
        // A read whose value the build holds whole (a text every element it reaches is) loads nothing.
        let read = self
            .after(at)?
            .get(usize::from(instruction.result_register()))
            .cloned()
            .ok_or("a read past the frame")?;
        if read.whole()
            && matches!(
                kinds::operand(&self.context(), state, instruction.operand_b()),
                Ok(Val::Array(..))
            )
        {
            let placeholder = code::constant(self.b, self.module.pointer, 0);
            return Ok(ClosedPlans {
                element_read: Some(ElementAt::Known(placeholder, Rep::Static)),
                ..ClosedPlans::default()
            });
        }
        let (site, shared) = match kinds::operand(&self.context(), state, instruction.operand_b()) {
            Ok(Val::Array(function, pc)) => ((function, pc), false),
            Ok(Val::Arrays(sites)) => (
                super::union::union_site(&self.module.analysis.facts, &sites.get())?,
                true,
            ),
            _ => return self.argument_plan(at, state, instruction),
        };
        let (function, pc) = site;
        if shared && !self.guarded(at) {
            let key = kinds::index_kind(kinds::operand(
                &self.context(),
                state,
                instruction.operand_c(),
            )?);
            return match key {
                Val::Int(_)
                | Val::Number
                | Val::Real(..)
                | Val::Integer(_)
                | Val::NumberOptional(_) => {
                    self.unbounded_element_plan(at, instruction, site, &key)
                }
                other => Err(format!("an element of a union of arrays at {other:?}")),
            };
        }
        // An index the relations of this point bound below the literal's length (`trails::in_bounds`).
        let bounded = self.guarded(at)
            || instruction.operand_c().register_index().is_some_and(|key| {
                let holder = super::ops::holder(&self.context(), at, instruction.register_b());
                trails::in_bounds(
                    state,
                    &self.kinds.relations[at],
                    key,
                    kinds::Bound {
                        site: (function, pc),
                        holder,
                    },
                )
            });
        // A key that is an int32 in the literal's bounds or absent reads its element or `undefined` (`Val::Optional`).
        if let Ok(key @ Val::Optional(range, _)) =
            kinds::operand(&self.context(), state, instruction.operand_c()).map(kinds::index_kind)
        {
            return self.optional_element_plan(at, instruction, (function, pc), (&key, range));
        }
        // A Number key, or a growing array's int32 key no comparison bounded, is tested (`ops::element`).
        match kinds::operand(&self.context(), state, instruction.operand_c()).map(kinds::index_kind)
        {
            Ok(key @ (Val::Number | Val::Real(..) | Val::Integer(_))) => {
                return self.unbounded_element_plan(at, instruction, (function, pc), &key);
            }
            Ok(key @ Val::Int(_))
                if !bounded && self.module.analysis.facts.grown((function, pc)).is_some() =>
            {
                return self.unbounded_element_plan(at, instruction, (function, pc), &key);
            }
            _ => {}
        }
        // A covered access the fast copy steps reads at its stepped address (`loop_step`).
        if let Some(plan) = self.stepped_plan(at, (function, pc))? {
            return Ok(plan);
        }
        // A fixed literal's element at an index the build fixes stays in its variable, guarded or not.
        if self.module.analysis.facts.grown((function, pc)).is_none() {
            if let Some(at) = self.held_element(state, instruction, (function, pc))? {
                return Ok(ClosedPlans {
                    element_read: Some(at),
                    ..ClosedPlans::default()
                });
            }
        }
        // An index a comparison bounded below the array's length reads one of its values, with no test: a fixed
        // literal's words, or a growing array's values through its record.
        if bounded {
            let site = (function, pc);
            let element = place(0, &self.module.analysis.facts.values(site))?;
            let at = match self.module.analysis.facts.grown(site) {
                Some(_) => {
                    let array = usize::from(
                        instruction
                            .operand_b()
                            .register_index()
                            .ok_or("an array of no register")?,
                    );
                    let values = self.grown_values(array);
                    self.indexed_at(at, instruction, element, Some(values))
                }
                None => self.indexed_at(at, instruction, element, None),
            };
            return Ok(ClosedPlans {
                element_read: Some(at),
                ..ClosedPlans::default()
            });
        }
        self.fixed_or_masked_plan(at, state, instruction, (function, pc))
    }

    /// The plan of a read of the literal at `(function, pc)` at a key no comparison bounds: at an index the build fixes,
    /// its element's variable or sealed word; at a key masked into the literal, the union of the elements it reaches;
    /// else a tested read (`unbounded_element_plan`).
    fn fixed_or_masked_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        (function, pc): (u32, u32),
    ) -> Result<ClosedPlans, String> {
        let site = (function, pc);
        let Some(index) = ops::fixed_index(&self.context(), state, instruction.operand_c(), site)
        else {
            return self.masked_plan(at, state, instruction, site);
        };
        let at = match self.held_element(state, instruction, (function, pc))? {
            Some(at) => at,
            None => {
                let (offset, element) = self.element_at((function, pc), index)?;
                ElementAt::Sealed(place(offset, &element)?)
            }
        };
        Ok(ClosedPlans {
            element_read: Some(at),
            ..ClosedPlans::default()
        })
    }

    /// The plan of an element read at a key whose range is masked into the literal: the union of the elements it
    /// reaches; any other key's is the unbounded read's (`unbounded_element_plan`).
    fn masked_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        (function, pc): (u32, u32),
    ) -> Result<ClosedPlans, String> {
        let Ok(key @ Val::Int(range)) =
            kinds::operand(&self.context(), state, instruction.operand_c())
        else {
            return Ok(ClosedPlans::default());
        };
        if !ops::masked_within(&self.context(), (function, pc), range) {
            return self.unbounded_element_plan(at, instruction, (function, pc), &key);
        }
        let element =
            super::union::masked_element(&self.context(), (function, pc), ops::masked(range)?)?;
        Ok(ClosedPlans {
            element_read: Some(self.indexed_at(at, instruction, place(0, &element)?, None)),
            ..ClosedPlans::default()
        })
    }

    /// The plan of an element read at a key that is an int32 or absent (`Val::Optional`): the key's int32 and its tag
    /// (the word's low half, `closed_code::optional_present`), and the word of `undefined` in the result's kind, which the read selects
    /// where the key is absent.
    fn optional_element_plan(
        &mut self,
        at: usize,
        instruction: WideInstruction,
        site: (u32, u32),
        (key, range): (&Val, quench_runtime::typed_ir::IntRange),
    ) -> Result<ClosedPlans, String> {
        let element = super::union::masked_element(&self.context(), site, ops::masked(range)?)?;
        let result = self.after(at)?[usize::from(instruction.result_register())];
        let absent = self.absent_hole(&element, &result)?.ok_or_else(|| {
            format!("an element of {element:?} read as {result:?} at an absent key")
        })?;
        let slot = usize::from(
            instruction
                .operand_c()
                .register_index()
                .ok_or("an absent key of no register")?,
        );
        let Held::Number(word, RANK_OPTIONAL) = self.read(slot, key) else {
            return Err("an absent key of no int32-or-absent word".into());
        };
        let (index, present) = (
            code::truncated(self.b, word),
            code::optional_present(self.b, word),
        );
        Ok(ClosedPlans {
            element_read: Some(ElementAt::Optional {
                element: place(0, &element)?,
                index,
                present,
                absent,
                through: None,
            }),
            ..ClosedPlans::default()
        })
    }

    /// The plan of an element read at an int32 key no fact bounds into the literal (`ops::element`): the key tested
    /// against the literal's length (`closed_code::bounded_index`), its element where it lies inside, else `undefined`
    /// in the result's kind.
    fn unbounded_element_plan(
        &mut self,
        at: usize,
        instruction: WideInstruction,
        site: (u32, u32),
        key: &Val,
    ) -> Result<ClosedPlans, String> {
        let analysis = &self.module.analysis;
        let grown = analysis.facts.grown(site).is_some();
        let fixed = super::heap::literal_length(&analysis.bodies, &analysis.facts, site);
        let element = analysis.facts.values(site);
        let result = self.after(at)?[usize::from(instruction.result_register())];
        let absent = self.absent_hole(&element, &result)?.ok_or_else(|| {
            format!("an element of {element:?} read as {result:?} past the literal")
        })?;
        let array = usize::from(
            instruction
                .operand_b()
                .register_index()
                .ok_or("an array of no register")?,
        );
        // A literal's length is its count, Static; a growing array's, its header's length word.
        let length = match (grown, fixed) {
            (false, Some(length)) => code::constant(self.b, ir::types::I32, length as i64),
            (true, _) => self.grown_length(array),
            (false, None) => return Err("an element read of no literal".into()),
        };
        let slot = usize::from(
            instruction
                .operand_c()
                .register_index()
                .ok_or("a key of no register")?,
        );
        let (index, present) = self.key_index(slot, key, grown, length)?;
        Ok(ClosedPlans {
            element_read: Some(ElementAt::Optional {
                element: place(0, &element)?,
                index,
                present,
                absent,
                through: grown.then(|| self.grown_values(array)),
            }),
            ..ClosedPlans::default()
        })
    }

    /// The hole a read past an element of `element` takes, as a result of kind `result` holds it (`closed::Absent`);
    /// `None` where the result's kind holds no hole of that element.
    fn absent_hole(&self, element: &Val, result: &Val) -> Result<Option<closed::Absent>, String> {
        Ok(match result {
            kind if kind.is_pointer() && element.is_pointer() => Some(closed::Absent::Word(
                self.module.pointer,
                super::register_emit::UNDEFINED_WORD,
            )),
            // An int32-or-absent element's hole is its absent word, a binary64's NaN: the result holds it as the
            // element does.
            Val::Optional(..) | Val::NumberOptional(_)
                if element.held_rank() == result.held_rank() =>
            {
                Some(absent_word(element)?)
            }
            // An int32 element read where the key may lie past the literal is its sign-extended word, the hole
            // `ABSENT_INT32` (`closed::held_as_absent`).
            Val::Optional(..) if element.held_rank() == Some(RANK_INT32) => {
                Some(closed::Absent::Word(ir::types::I64, code::ABSENT_INT32))
            }
            _ => None,
        })
    }

    /// The index a read of a growing array or a fixed literal takes at `key` (in frame slot `slot`) against `length`, and
    /// whether it lies in the array. A growing array's element is read in the branch the test takes, so its index stays
    /// unclamped there; a fixed literal's load clamps to 0 where absent, so it needs no branch. An `Integer` key is
    /// integral already, so it takes no integrality test (`closed_code::integer_index`).
    fn key_index(
        &mut self,
        slot: usize,
        key: &Val,
        grown: bool,
        length: ir::Value,
    ) -> Result<(ir::Value, ir::Value), String> {
        Ok(match (self.read(slot, key), grown) {
            (Held::Number(number, super::kinds::RANK_NUMBER), _)
                if matches!(key, Val::Integer(_)) =>
            {
                code::integer_index(self.b, number, length)
            }
            (Held::Number(number, super::kinds::RANK_INT32), true) => {
                (number, code::in_bounds(self.b, number, length))
            }
            (Held::Number(number, super::kinds::RANK_INT32), false) => {
                code::bounded_index(self.b, number, length)
            }
            (Held::Number(number, super::kinds::RANK_NUMBER), true) => {
                code::number_test(self.b, number, length)
            }
            (Held::Number(number, super::kinds::RANK_NUMBER), false) => {
                code::bounded_number_index(self.b, number, length)
            }
            _ => return Err("an element key of no number".into()),
        })
    }

    /// The plan of an indexed store into an array literal (`heap::store_element` bounded its key into the
    /// literal): the element's place past the word the key's int32 indexes, the value widened where the
    /// elements hold binary64s and it is an int32.
    fn element_store_plan(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let (site, shared) = match kinds::register(state, instruction.register_b())? {
            Val::Array(function, pc) => ((function, pc), false),
            Val::Arrays(sites) => (
                super::union::union_site(&self.module.analysis.facts, &sites.get())?,
                true,
            ),
            other => return Err(format!("an element store into {other:?}")),
        };
        let element = self.module.analysis.facts.values(site);
        let grown = self.module.analysis.facts.grown(site).is_some();
        let grow = if grown {
            self.element_grow(at, state, instruction, (site, shared), &element)?
        } else {
            None
        };
        let kind = kinds::register(state, instruction.register_a())?;
        let widen = self.element_store_widen(&kind, &element)?;
        Ok(ClosedPlans {
            element_store: Some(closed::ElementStore {
                place: place(0, &element)?,
                widen,
                through: grown.then_some(instruction.register_b()),
                grow,
                step: self.step_at(at),
            }),
            ..ClosedPlans::default()
        })
    }

    /// Whether a store of a value of kind `kind` into an array of `element` widens it to the element's word: an int32
    /// does (`closed::widened`), an int32-or-absent is its Number in a binary64 element (`Rep::Optional`).
    fn element_store_widen(&self, kind: &Val, element: &Val) -> Result<bool, String> {
        Ok(match (kind.held_rank(), element.held_rank()) {
            (Some(from), Some(to)) if from == to => false,
            (Some(RANK_INT32), Some(_)) => true,
            (Some(RANK_OPTIONAL), Some(RANK_NUMBER)) => false,
            (None, None) if kind.is_pointer() && element.is_pointer() => false,
            // A string in another form is its string value, a value of another kind a dynamic word
            // (`Emitter::converted_element`).
            (None, None) if kind.string() && element.string_value() => false,
            _ if matches!(element, Val::Dynamic(..)) => false,
            _ => {
                return Err(format!(
                    "an element store of {kind:?} in an array of {element:?}"
                ));
            }
        })
    }

    /// The growth a store into a growing array (`site`, `shared` where its register holds several arrays) needs, where
    /// no comparison bounded its key below the length: the growth edge and the operands it takes, which the store
    /// checks at the write (`ElementGrow`), after its value is computed. `None` where a comparison bounded the key.
    fn element_grow(
        &mut self,
        at: usize,
        state: &[Val],
        instruction: WideInstruction,
        (site, shared): ((u32, u32), bool),
        element: &Val,
    ) -> Result<Option<closed::ElementGrow>, String> {
        let array = kinds::Bound {
            site,
            holder: super::ops::holder(&self.context(), at, instruction.register_b()),
        };
        if self.guarded(at)
            || (!shared
                && trails::in_bounds(
                    state,
                    &self.kinds.relations[at],
                    instruction.register_c(),
                    array,
                ))
        {
            return Ok(None);
        }
        let array = kinds::register(state, instruction.register_b())?;
        let Held::Pointer(array) = self.read(usize::from(instruction.register_b()), &array) else {
            return Err("an element store into no array".into());
        };
        let key_kind = kinds::register(state, instruction.register_c())?;
        // The 64-bit key: an int32 sign-extended, an `Integer` (a binary64 integer) converted, saturated past `i64`.
        let key = match (
            self.read(usize::from(instruction.register_c()), &key_kind),
            &key_kind,
        ) {
            (Held::Number(key, RANK_INT32), _) => code::sign_extended(self.b, key),
            (Held::Number(key, super::kinds::RANK_NUMBER), Val::Integer(_)) => {
                code::integer_key(self.b, key)
            }
            // Any other Number is checked to be an int32: one that is not names a property.
            (Held::Number(key, super::kinds::RANK_NUMBER), _) => {
                let int32 = self.int32_or_restart(key);
                code::sign_extended(self.b, int32)
            }
            _ => return Err("an element store at no int32 or Integer key".into()),
        };
        // A key the analysis did not bound below 0 (`heap::store_element`) is checked: a negative one names a property.
        if key_kind.integer().is_none_or(|range| range.min < 0) {
            let zero = code::constant(self.b, ir::types::I64, 0);
            self.restart_unless(|b, held, restart| code::branch_below(b, key, zero, restart, held));
        }
        let absent = self.hole_word(element)?;
        let length = self.grown_length(usize::from(instruction.register_b()));
        self.note_call();
        Ok(Some(closed::ElementGrow {
            edge: self.edge_callee(Edge::ArrayReserve),
            register: instruction.register_b(),
            array,
            length,
            key,
            absent,
        }))
    }

    /// The plan of an indexed read of `process.argv`: the host reads the argument at the edge into the
    /// result's words (its bytes and length), and the row defines the Static value it is to the build.
    fn argument_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<ClosedPlans, String> {
        let held = self.argument(state, instruction)?;
        let result = usize::from(instruction.result_register());
        let kind = self
            .after(pc)?
            .get(result)
            .cloned()
            .ok_or("an argument read past the frame")?;
        self.write(result, &kind, held);
        let placeholder = code::constant(self.b, self.module.pointer, 0);
        Ok(ClosedPlans {
            element_read: Some(ElementAt::Known(placeholder, Rep::Static)),
            ..ClosedPlans::default()
        })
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
        property: None,
    })
}

/// The place of an object's field `atom` of `kind` at byte `offset`: `place`, in the alias region of its property.
pub(super) fn property_place(
    offset: usize,
    kind: &Val,
    atom: u32,
) -> Result<sealed::Place, String> {
    Ok(sealed::Place {
        property: Some(atom),
        ..place(offset, kind)?
    })
}
