//! The specializer's `Stage` implementation: each staged operation emits its residual as Cranelift IR.

use super::*;
use quench_edge::ShapeId;

impl quench_runtime::staged::machine::Machine for Emit<'_, '_> {
    type Word = ir::Value;

    fn operate(
        &mut self,
        operator: quench_runtime::wasm::integer::I64BinaryOperator,
        width: quench_runtime::staged::wasm::Width,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        self.machine().operate(operator, width, left, right)
    }

    fn convert(
        &mut self,
        operator: quench_runtime::wasm::conversion::ScalarConversionOperator,
        value: ir::Value,
    ) -> ir::Value {
        self.machine().convert(operator, value)
    }
}

impl Stage for Emit<'_, '_> {
    type Proof = super::super::super::EmitProof;
    /// Any integer: nonzero holds.
    type Cond = ir::Value;
    type Miss = ir::Block;
    type Imm = EmitImm;
    fn call(&mut self, _kind: quench_runtime::staged::CallKind) {}
    fn allocate(&mut self, _kind: quench_runtime::staged::AllocKind) {}
    fn heap_read(&mut self) {}
    fn heap_write(&mut self) {}

    fn site(&mut self, v: u64) -> EmitImm {
        EmitImm::Const(v)
    }
    fn shape_site(&mut self, shape: ShapeId) -> EmitImm {
        // The immediate is the shape's word: its raw id, with the symbolic tag on a guessed shape.
        let word = shape.raw();
        let tag = quench_runtime::staged::ic::SYMBOLIC_SHAPE;
        if word & tag != 0 {
            EmitImm::Shape(word & !tag)
        } else {
            EmitImm::Const(u64::from(word))
        }
    }
    fn image_word(&mut self, word: quench_runtime::staged::ImageWord, key: u32) -> EmitImm {
        EmitImm::Image(word, key)
    }
    fn load_site(&mut self, at: Access, base: ir::Value, offset: EmitImm) -> ir::Value {
        match offset {
            EmitImm::Const(bits) => self.load_u64(at, base, bits as i32),
            EmitImm::Shape(_) | EmitImm::Image(..) => {
                unreachable!("a shape or a holder's word is never an offset")
            }
        }
    }
    fn shape_in_site(&mut self, shape: ir::Value, shapes: &[ShapeId]) -> ir::Value {
        self.shape_in(shape, shapes)
    }

    fn constant(&mut self, bits: u64) -> ir::Value {
        emit_stage_rules::constant(self.machine(), Lane::I64, bits as i64)
    }
    /// A read-only word is a plain `load` and a `uextend`: the egraph merges and hoists only
    /// plain loads, and the extend folds into the target's zero-extending load.
    fn load_u32(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::load_u32(self.machine(), at.mutability, flags, base, offset)
    }
    fn load_u64(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::load(self.machine(), Lane::I64, flags, base, offset)
    }
    fn load_u8(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::load_extended(self.machine(), Lane::I8, Extend::Zero, Lane::I64, flags, base, offset)
    }
    fn load_u16(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::load_extended(self.machine(), Lane::I16, Extend::Zero, Lane::I64, flags, base, offset)
    }
    fn load_table(&mut self, at: Access, address: ir::Value) -> ir::Value {
        self.load_u64(at, address, 0)
    }
    /// The immediate forms (`iadd_imm_s`, `imul_imm_s`, ...): a constant an operand of the
    /// instruction, not a register holding it. An element's address is then an index scaled in
    /// the load itself (`[values, index, lsl #3]`) where a `mov` of 8 and a `mul` left two
    /// instructions the C a programmer writes for the same access never executes.
    fn add_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        match imm.into() {
            EmitImm::Const(bits) => emit_stage_rules::binary_imm(self.machine(), Binary::Add, a, bits as i64),
            imm => {
                let v = self.word(imm);
                emit_stage_rules::binary(self.machine(), Binary::Add, a, v)
            }
        }
    }
    fn imm_word(&mut self, imm: EmitImm) -> ir::Value {
        self.word(imm)
    }
    /// A power of two is a shift, which the backend folds into the addressing mode of the access
    /// that follows (`[values, index, lsl #3]`): an element's index costs no instruction of its own,
    /// where `mul` by a register holding 8 costs two.
    fn mul_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        match imm.into() {
            EmitImm::Const(bits) => emit_stage_rules::mul_imm(self.machine(), a, bits),
            imm => {
                let v = self.word(imm);
                emit_stage_rules::binary(self.machine(), Binary::Mul, a, v)
            }
        }
    }
    fn and_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        match imm.into() {
            EmitImm::Const(bits) => emit_stage_rules::binary_imm(self.machine(), Binary::And, a, bits as i64),
            imm => {
                let v = self.word(imm);
                emit_stage_rules::binary(self.machine(), Binary::And, a, v)
            }
        }
    }
    fn or_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        match imm.into() {
            EmitImm::Const(bits) => emit_stage_rules::binary_imm(self.machine(), Binary::Or, a, bits as i64),
            imm => {
                let v = self.word(imm);
                emit_stage_rules::binary(self.machine(), Binary::Or, a, v)
            }
        }
    }
    fn shr_imm(&mut self, a: ir::Value, shift: impl Into<EmitImm>) -> ir::Value {
        match shift.into() {
            EmitImm::Const(bits) => {
                emit_stage_rules::binary_imm(self.machine(), Binary::ShiftRightUnsigned, a, bits as i64)
            }
            shift => {
                let v = self.word(shift);
                emit_stage_rules::binary(self.machine(), Binary::ShiftRightUnsigned, a, v)
            }
        }
    }
    fn sar32_imm(&mut self, a: ir::Value, shift: u32) -> ir::Value {
        let low = self.narrow(a);
        let shifted =
            emit_stage_rules::binary_imm(self.machine(), Binary::ShiftRightSigned, low, i64::from(shift));
        self.widen(shifted)
    }
    /// Compared at `a`'s width: a record's 32-bit shape word against a shape id is a 32-bit test.
    fn eq_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        self.compare_imm(Relation::Equal, a, imm.into())
    }
    fn ne_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        self.compare_imm(Relation::NotEqual, a, imm.into())
    }
    /// A choice between a double and a word of an integer lane reads the word as its bits, as the
    /// interpreter's untyped words are (`int_case`: an int's double or the double a tagged word is).
    fn select(&mut self, cond: ir::Value, then: ir::Value, otherwise: ir::Value) -> ir::Value {
        let (then, otherwise) = match (
            emit_stage_rules::lane(self.machine(), then),
            emit_stage_rules::lane(self.machine(), otherwise),
        ) {
            (Lane::F64, Lane::I64) => (then, self.f64_from_bits(otherwise)),
            (Lane::I64, Lane::F64) => (self.f64_from_bits(then), otherwise),
            _ => (then, otherwise),
        };
        emit_stage_rules::select(self.machine(), cond, then, otherwise)
    }
    fn store_u32(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::store(self.machine(), Lane::I32, flags, (value, false), base, offset);
    }
    fn store_u64(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::store(self.machine(), Lane::I64, flags, (value, false), base, offset);
    }
    fn store_private_u32(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::store(self.machine(), Lane::I32, flags, (value, true), base, offset);
    }
    fn store_private_u64(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::store(self.machine(), Lane::I64, flags, (value, true), base, offset);
    }
    /// Whether the store needs no barrier log: the shared tag and mark test. A value the frame
    /// proved immediate never asks (`staged::store`); a stage with no payload answers no, and
    /// the store leaves at its miss.
    fn store_gate(
        &mut self,
        space: quench_runtime::staged::StagedRecordSpace,
        record_id: ir::Value,
        value: ir::Value,
    ) -> ir::Value {
        self.gate_word(|stage, payload, watch, logged| {
            quench_runtime::staged::barrier::store_unlogged(
                stage,
                payload,
                watch,
                super::super::super::store_mark_list(space),
                record_id,
                value,
                logged,
            )
        })
    }
    /// Whether a store of a value the slot's type holds needs no barrier log
    /// (`Heap::held_store_unlogged`): slot observation sees nothing of it, so the tracking bit of
    /// the gate word is not asked; old records keep no counts (`counts_clear`), and a heap value's
    /// owner is unmarked (`barrier::value_unlogged`). A stage with no payload answers no, and the
    /// store leaves at its miss.
    fn held_store_gate(
        &mut self,
        space: quench_runtime::staged::StagedRecordSpace,
        record_id: ir::Value,
        value: ir::Value,
    ) -> ir::Value {
        self.held_value_gate(space, record_id, value)
    }
    /// Whether an immediate store needs no barrier log: the gate word's counts bit is clear. A stage
    /// with no payload is open: no heap keeps counts.
    fn immediate_store_open(&mut self) -> ir::Value {
        let Some(payload) = self.gate else {
            return emit_stage_rules::constant(self.machine(), Lane::I8, 1);
        };
        self.counts_clear(payload)
    }
    fn ult(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        self.compare(Relation::UnsignedLess, a, b)
    }
    fn eq(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        self.compare(Relation::Equal, a, b)
    }
    /// A do-while in a header block whose parameters are the carried words. The body is emitted into the
    /// header: its `go_on` branches back to the header with the next words, or on to the exit block, whose
    /// parameters are the final words. The header is sealed after the back edge.
    fn loop_words<const N: usize>(
        &mut self,
        init: [ir::Value; N],
        mut body: impl FnMut(&mut Self, [ir::Value; N]) -> (ir::Value, [ir::Value; N]),
    ) -> [ir::Value; N] {
        let kinds = init.map(|word| self.builder.func().dfg.value_type(word));
        let (header, exit) = (self.builder.create_block(), self.builder.create_block());
        let carried: [ir::Value; N] =
            std::array::from_fn(|index| self.builder.append_block_param(header, kinds[index]));
        let finals: [ir::Value; N] =
            std::array::from_fn(|index| self.builder.append_block_param(exit, kinds[index]));
        emit_stage_rules::goto(self.machine(), header, &init[..]);
        self.builder.switch_to_block(header);
        let (go_on, next) = body(self, carried);
        emit_stage_rules::branch_if(self.machine(), go_on, (header, &next[..]), (exit, &next[..]));
        self.builder.seal_block(header);
        self.builder.switch_to_block(exit);
        self.builder.seal_block(exit);
        finals
    }
    fn uextend32(&mut self, a: ir::Value) -> ir::Value {
        emit_stage_rules::uextend32(self.machine(), a)
    }
    fn ugt_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        self.compare_imm(Relation::UnsignedGreater, a, imm.into())
    }
    fn load_i8(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::load_extended(self.machine(), Lane::I8, Extend::Sign, Lane::I32, flags, base, offset)
    }
    fn load_i16(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::load_extended(self.machine(), Lane::I16, Extend::Sign, Lane::I32, flags, base, offset)
    }
    fn load_i32(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::load(self.machine(), Lane::I32, flags, base, offset)
    }
    fn load_f32(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::load(self.machine(), Lane::F32, flags, base, offset)
    }
    fn load_f64(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::load(self.machine(), Lane::F64, flags, base, offset)
    }
    fn f64_from_bits(&mut self, bits: ir::Value) -> ir::Value {
        emit_stage_rules::f64_from_bits(self.machine(), bits)
    }
    fn box_number(&mut self, number: quench_runtime::staged::Float64<ir::Value>) -> ir::Value {
        super::super::super::emit_js_box_number(self.builder, number)
    }
    fn store_u8(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::store(self.machine(), Lane::I8, flags, (value, false), base, offset);
    }
    fn store_u16(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::store(self.machine(), Lane::I16, flags, (value, false), base, offset);
    }
    fn store_f32(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::store(self.machine(), Lane::F32, flags, (value, false), base, offset);
    }
    fn store_f64(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = self.builder.region_flags(at, offset);
        emit_stage_rules::store(self.machine(), Lane::F64, flags, (value, false), base, offset);
    }
    /// NaN is zero, the rest clamps and rounds half to even (`nearest`) before the saturating conversion.
    fn clamp_u8(&mut self, a: ir::Value) -> ir::Value {
        emit_stage_rules::clamp_u8(self.machine(), a)
    }
    fn not(&mut self, cond: ir::Value) -> ir::Value {
        self.i32_is_zero(cond)
    }
    fn any(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        self.or(a, b)
    }
    fn all(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        emit_stage_rules::binary(self.machine(), Binary::And, a, b)
    }
    fn pick(&mut self, cond: ir::Value, then: ir::Value, otherwise: ir::Value) -> ir::Value {
        emit_stage_rules::select(self.machine(), cond, then, otherwise)
    }
    /// An ahead image's guessed shapes (`ic::SYMBOLIC_SHAPE`) are each compared with their
    /// symbol; the others form the set (`shape_in_set`).
    fn shape_in(&mut self, shape: ir::Value, shapes: &[ShapeId]) -> ir::Value {
        let word = emit_stage_rules::narrow_word(self.machine(), shape);
        let tag = quench_runtime::staged::ic::SYMBOLIC_SHAPE;
        let (guessed, known): (Vec<u32>, Vec<u32>) =
            shapes.iter().map(|shape| shape.raw()).partition(|word| *word & tag != 0);
        let mut member =
            (!known.is_empty()).then(|| super::super::shape_in_set(self.builder, word, &known));
        for shape in guessed {
            let symbol = self.word(EmitImm::Shape(shape & !tag));
            let symbol = self.narrow(symbol);
            let same = emit_stage_rules::compare(self.machine(), Relation::Equal, word, symbol);
            member = Some(match member {
                Some(member) => self.or(member, same),
                None => same,
            });
        }
        member.expect("a shape set is non-empty")
    }
    fn number_truthy(&mut self, bits: ir::Value) -> ir::Value {
        let number = emit_stage_rules::f64_from_bits(self.machine(), bits);
        numbers::number_truthy(self.machine(), number)
    }
    fn choose(
        &mut self,
        cond: ir::Value,
        then: impl FnOnce(&mut Self) -> ir::Value,
        otherwise: impl FnOnce(&mut Self) -> ir::Value,
    ) -> ir::Value {
        self.choose_arms(cond, then, otherwise, false)
    }
    fn effect_if(
        &mut self,
        cond: ir::Value,
        then: impl FnOnce(&mut Self),
        cold: impl FnOnce(&mut Self),
    ) {
        self.effect_arms(cond, None::<fn(&mut Self) -> ir::Value>, then, cold)
    }
    fn effect_if_both(
        &mut self,
        first: ir::Value,
        second: impl FnOnce(&mut Self) -> ir::Value,
        then: impl FnOnce(&mut Self),
        cold: impl FnOnce(&mut Self),
    ) {
        self.effect_arms(first, Some(second), then, cold)
    }
    fn guard_status(&mut self, cond: ir::Value, miss: ir::Block) -> Option<()> {
        let passed = self.builder.create_block();
        emit_stage_rules::branch_if(self.machine(), cond, (passed, &[]), (miss, &[]));
        self.builder.switch_to_block(passed);
        self.builder.seal_block(passed);
        Some(())
    }
    fn guard(&mut self, cond: ir::Value, miss: ir::Block) -> Option<()> {
        // A condition the stage knows true passes: no branch.
        #[cfg(not(feature = "test-support"))]
        if self.known(cond) == Some(true) {
            return Some(());
        }
        emit_js_guard(self.builder, cond, miss);
        Some(())
    }
    fn known(&self, cond: ir::Value) -> Option<bool> {
        fold::constant(&self.builder.func().dfg, cond).map(|bits| bits != 0)
    }
}

impl ArenaStage for Emit<'_, '_> {
    /// The walk unrolled up to the tier's bound; a longer chain is undecided, for the caller's
    /// residual.
    fn walk_prototypes(
        &mut self,
        object: ir::Value,
        target: ir::Value,
        max_depth: u32,
    ) -> (ir::Value, ir::Value) {
        let links = max_depth.min(crate::compiled::tier_policy::PROTOTYPE_UNROLL_LINKS);
        quench_runtime::staged::object::walk_prototypes(self, object, target, links)
    }

    fn table(&mut self, table: Table, _: Resolve) -> ir::Value {
        match table {
            Table::PropertyValues => match (self.property_values, self.payload) {
                (Some(base), _) => base,
                (None, Some(payload)) => {
                    super::super::super::emit_js_property_values(self.builder, payload).0
                }
                (None, None) => panic!("an operation addressing the arena has its base"),
            },
            Table::ObjectRecords => match self.payload {
                Some(payload) => super::super::super::emit_js_arena_base(self.builder, payload, table),
                None => panic!("an operation addressing the object records has its payload"),
            },
            Table::ArrayRecords => match self.payload {
                Some(payload) => super::super::super::emit_js_arena_base(self.builder, payload, table),
                None => panic!("an operation addressing the array records has its payload"),
            },
            Table::ExtrasRecords => match self.payload {
                Some(payload) => super::super::super::emit_js_arena_base(self.builder, payload, table),
                None => panic!("an operation addressing a heap arena has its payload"),
            },
            Table::ElementRuns => match self.payload {
                Some(payload) => super::super::super::emit_js_element_run_base(self.builder, payload),
                None => panic!("an operation addressing the element runs has its payload"),
            },
            Table::EnvironmentRuns => match self.payload {
                Some(payload) => super::super::super::emit_js_environment_run_base(self.builder, payload),
                None => panic!("an operation addressing the environment runs has its payload"),
            },
            Table::FunctionRecords => match self.payload {
                Some(payload) => super::super::super::emit_js_arena_base(self.builder, payload, table),
                None => panic!("an operation addressing the function records has its payload"),
            },
            Table::StringRecords
            | Table::IteratorRecords
            | Table::CollectionRecords
            | Table::LatinUnits
            | Table::WideUnits => match self.payload {
                Some(payload) => super::super::super::emit_js_arena_base(self.builder, payload, table),
                None => panic!("an operation addressing a heap arena has its payload"),
            },
            // The table is a static that never moves; in-process code embeds its address.
            Table::Layouts => {
                self.constant(quench_runtime::tier_surface::layouts::table_base() as u64)
            }
        }
    }
}

/// A compiled stage never rewrites words: a requicken leaves through its miss edge, and the interpreter
/// switches the record when it runs the row after the exit (its feedback retires this code).
impl quench_runtime::staged::helpers::requicken::Requicken for Emit<'_, '_> {
    type Record = ();
    type Row = quench_runtime::vm::engine_types::LaneRow;

    fn requicken<A: Copy>(
        &mut self,
        _record: (),
        _to: quench_runtime::vm::engine_types::LaneRow,
        _assumed: A,
        _miss: ir::Block,
    ) -> Option<()> {
        None
    }
}
