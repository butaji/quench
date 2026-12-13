//! The specializer's `Stage` implementation: each staged operation emits its residual as Cranelift IR.

use super::*;

impl Stage for Emit<'_, '_> {
    type Proof = super::super::super::EmitProof;
    type Word = ir::Value;
    /// Any integer: nonzero holds.
    type Cond = ir::Value;
    type Miss = ir::Block;
    type Imm = EmitImm;

    fn site(&mut self, v: u64) -> EmitImm {
        EmitImm::Const(v)
    }
    fn shape_site(&mut self, shape: u32) -> EmitImm {
        let tag = quench_runtime::staged::ic::SYMBOLIC_SHAPE;
        if shape & tag != 0 {
            EmitImm::Shape(shape & !tag)
        } else {
            EmitImm::Const(u64::from(shape))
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
    fn shape_in_site(&mut self, shape: ir::Value, shapes: &[u32]) -> ir::Value {
        self.shape_in(shape, shapes)
    }

    fn constant(&mut self, bits: u64) -> ir::Value {
        self.raw_const(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I64, bits as i64)
    }
    /// A read-only word is a plain `load` and a `uextend`: the egraph merges and hoists only
    /// plain loads, and the extend folds into the target's zero-extending load.
    fn load_u32(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = regions::flags_at(self.builder.func, at, offset);
        match at.mutability {
            Mutability::Readonly => {
                let word = self.raw_load(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I32, flags, base, offset);
                self.widen(word)
            }
            Mutability::Mutable => {
                self.raw_load_extended(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I32, Extend::Zero, Lane::I64, flags, base, offset)
            }
        }
    }
    fn load_u64(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_load(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I64, flags, base, offset)
    }
    fn load_u8(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_load_extended(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I8, Extend::Zero, Lane::I64, flags, base, offset)
    }
    fn load_u16(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_load_extended(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I16, Extend::Zero, Lane::I64, flags, base, offset)
    }
    fn load_table(&mut self, at: Access, address: ir::Value) -> ir::Value {
        self.load_u64(at, address, 0)
    }
    fn add(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::Add, a, b)
    }
    fn or(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::Or, a, b)
    }
    fn and(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::And, a, b)
    }
    fn shr(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::ShiftRightUnsigned, a, b)
    }
    /// The immediate forms (`iadd_imm_s`, `imul_imm_s`, ...): a constant an operand of the
    /// instruction, not a register holding it. An element's address is then an index scaled in
    /// the load itself (`[values, index, lsl #3]`) where a `mov` of 8 and a `mul` left two
    /// instructions the C a programmer writes for the same access never executes.
    fn add_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        match imm.into() {
            EmitImm::Const(bits) => self.raw_binary_imm(quench_runtime::staged::machine::Staged::hand_emit(), Binary::Add, a, bits as i64),
            imm => {
                let v = self.word(imm);
                self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::Add, a, v)
            }
        }
    }
    fn imm_word(&mut self, imm: EmitImm) -> ir::Value {
        self.word(imm)
    }
    fn mul_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        match (imm.into(), self.raw_lane(quench_runtime::staged::machine::Staged::hand_emit(), a)) {
            // A power of two is a shift, which the backend folds into the addressing mode of
            // the access that follows (`[values, index, lsl #3]`): an element's index costs no
            // instruction of its own, where `mul` by a register holding 8 costs two.
            (EmitImm::Const(0), _) => self.constant(0),
            (EmitImm::Const(bits), Lane::I64) if bits.is_power_of_two() => {
                self.raw_binary_imm(quench_runtime::staged::machine::Staged::hand_emit(), Binary::ShiftLeft, a, i64::from(bits.trailing_zeros()))
            }
            (EmitImm::Const(bits), Lane::I64) => self.raw_binary_imm(quench_runtime::staged::machine::Staged::hand_emit(), Binary::Mul, a, bits as i64),
            (imm, _) => {
                let v = self.word(imm);
                self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::Mul, a, v)
            }
        }
    }
    fn and_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        match imm.into() {
            EmitImm::Const(bits) => self.raw_binary_imm(quench_runtime::staged::machine::Staged::hand_emit(), Binary::And, a, bits as i64),
            imm => {
                let v = self.word(imm);
                self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::And, a, v)
            }
        }
    }
    fn or_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        match imm.into() {
            EmitImm::Const(bits) => self.raw_binary_imm(quench_runtime::staged::machine::Staged::hand_emit(), Binary::Or, a, bits as i64),
            imm => {
                let v = self.word(imm);
                self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::Or, a, v)
            }
        }
    }
    fn shr_imm(&mut self, a: ir::Value, shift: impl Into<EmitImm>) -> ir::Value {
        match shift.into() {
            EmitImm::Const(bits) => {
                self.raw_binary_imm(quench_runtime::staged::machine::Staged::hand_emit(), Binary::ShiftRightUnsigned, a, bits as i64)
            }
            shift => {
                let v = self.word(shift);
                self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::ShiftRightUnsigned, a, v)
            }
        }
    }
    fn sar32_imm(&mut self, a: ir::Value, shift: u32) -> ir::Value {
        let low = self.narrow(a);
        let shifted = self.raw_binary_imm(quench_runtime::staged::machine::Staged::hand_emit(), Binary::ShiftRightSigned, low, i64::from(shift));
        self.widen(shifted)
    }
    /// Compared at `a`'s width: a record's 32-bit shape word against a shape id is a 32-bit test.
    fn eq_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        self.compare_imm(Relation::Equal, a, imm.into())
    }
    fn ne_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        self.compare_imm(Relation::NotEqual, a, imm.into())
    }
    fn sub(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::Sub, a, b)
    }
    /// A choice between a double and a word of an integer lane reads the word as its bits, as the
    /// interpreter's untyped words are (`int_case`: an int's double or the double a tagged word is).
    fn select(&mut self, cond: ir::Value, then: ir::Value, otherwise: ir::Value) -> ir::Value {
        let (then, otherwise) = match (self.raw_lane(quench_runtime::staged::machine::Staged::hand_emit(), then), self.raw_lane(quench_runtime::staged::machine::Staged::hand_emit(), otherwise)) {
            (Lane::F64, Lane::I64) => (then, self.f64_from_bits(otherwise)),
            (Lane::I64, Lane::F64) => (self.f64_from_bits(then), otherwise),
            _ => (then, otherwise),
        };
        self.raw_select(quench_runtime::staged::machine::Staged::hand_emit(), cond, then, otherwise)
    }
    fn store_u32(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_store(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I32, flags, (value, false), base, offset);
    }
    fn store_u64(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_store(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I64, flags, (value, false), base, offset);
    }
    fn store_private_u32(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_store(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I32, flags, (value, true), base, offset);
    }
    fn store_private_u64(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_store(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I64, flags, (value, true), base, offset);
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
            return self.raw_const(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I8, 1);
        };
        self.counts_clear(payload)
    }
    fn assumption(&mut self, _watch: EmitImm) -> ir::Value {
        // A watched op never reaches emitted code: the specializer holds the watch's subject as a
        // code dependency instead (`StableHold::hold_holder`, `HeldShapes`), the invalidation hook
        // that replaces the test. An op that reached here anyway leaves at its miss.
        let zero = self.constant(0);
        self.ne_imm(zero, 0u32)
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
        let kinds = init.map(|word| self.builder.func.dfg.value_type(word));
        let (header, exit) = (self.builder.create_block(), self.builder.create_block());
        let carried: [ir::Value; N] =
            std::array::from_fn(|index| self.builder.append_block_param(header, kinds[index]));
        let finals: [ir::Value; N] =
            std::array::from_fn(|index| self.builder.append_block_param(exit, kinds[index]));
        self.goto(quench_runtime::staged::machine::Staged::hand_emit(), header, &init[..]);
        self.builder.switch_to_block(header);
        let (go_on, next) = body(self, carried);
        self.branch_if(quench_runtime::staged::machine::Staged::hand_emit(), go_on, (header, &next[..]), (exit, &next[..]));
        self.builder.seal_block(header);
        self.builder.switch_to_block(exit);
        self.builder.seal_block(exit);
        finals
    }
    fn uextend32(&mut self, a: ir::Value) -> ir::Value {
        if self.raw_lane(quench_runtime::staged::machine::Staged::hand_emit(), a) == Lane::I32 {
            self.widen(a)
        } else {
            a
        }
    }
    fn ugt_imm(&mut self, a: ir::Value, imm: impl Into<EmitImm>) -> ir::Value {
        self.compare_imm(Relation::UnsignedGreater, a, imm.into())
    }
    fn load_i8(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_load_extended(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I8, Extend::Sign, Lane::I32, flags, base, offset)
    }
    fn load_i16(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_load_extended(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I16, Extend::Sign, Lane::I32, flags, base, offset)
    }
    fn load_i32(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_load(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I32, flags, base, offset)
    }
    fn load_f32(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_load(quench_runtime::staged::machine::Staged::hand_emit(), Lane::F32, flags, base, offset)
    }
    fn load_f64(&mut self, at: Access, base: ir::Value, offset: i32) -> ir::Value {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_load(quench_runtime::staged::machine::Staged::hand_emit(), Lane::F64, flags, base, offset)
    }
    fn f64_from_bits(&mut self, bits: ir::Value) -> ir::Value {
        self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::Bitcast(Lane::F64), bits)
    }
    fn box_number(&mut self, number: quench_runtime::staged::Float64<ir::Value>) -> ir::Value {
        super::super::super::emit_js_box_number(self.builder, number)
    }
    fn store_u8(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_store(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I8, flags, (value, false), base, offset);
    }
    fn store_u16(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_store(quench_runtime::staged::machine::Staged::hand_emit(), Lane::I16, flags, (value, false), base, offset);
    }
    fn store_f32(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_store(quench_runtime::staged::machine::Staged::hand_emit(), Lane::F32, flags, (value, false), base, offset);
    }
    fn store_f64(&mut self, at: Access, base: ir::Value, offset: i32, value: ir::Value) {
        let flags = regions::flags_at(self.builder.func, at, offset);
        self.raw_store(quench_runtime::staged::machine::Staged::hand_emit(), Lane::F64, flags, (value, false), base, offset);
    }
    fn f32_to_f64(&mut self, a: ir::Value) -> ir::Value {
        self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::Promote, a)
    }
    fn f64_to_f32(&mut self, a: ir::Value) -> ir::Value {
        self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::Demote, a)
    }
    /// NaN is zero, the rest clamps and rounds half to even (`nearest`) before the saturating conversion.
    fn clamp_u8(&mut self, a: ir::Value) -> ir::Value {
        let (zero, max) = (
            self.raw_const(quench_runtime::staged::machine::Staged::hand_emit(), Lane::F64, f64::from(u8::MIN).to_bits() as i64),
            self.raw_const(quench_runtime::staged::machine::Staged::hand_emit(), Lane::F64, f64::from(u8::MAX).to_bits() as i64),
        );
        let unordered = self.raw_compare(quench_runtime::staged::machine::Staged::hand_emit(), Relation::FloatUnordered, a, a);
        let above = self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::FloatMax, a, zero);
        let clamped = self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::FloatMin, above, max);
        let rounded = self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::Nearest, clamped);
        let number = self.raw_select(quench_runtime::staged::machine::Staged::hand_emit(), unordered, zero, rounded);
        self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::ToUnsignedSaturating(Lane::I32), number)
    }
    fn not(&mut self, cond: ir::Value) -> ir::Value {
        self.i32_is_zero(cond)
    }
    fn any(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        self.or(a, b)
    }
    fn all(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        self.raw_binary(quench_runtime::staged::machine::Staged::hand_emit(), Binary::And, a, b)
    }
    fn pick(&mut self, cond: ir::Value, then: ir::Value, otherwise: ir::Value) -> ir::Value {
        self.raw_select(quench_runtime::staged::machine::Staged::hand_emit(), cond, then, otherwise)
    }
    /// An ahead image's guessed shapes (`ic::SYMBOLIC_SHAPE`) are each compared with their
    /// symbol; the others form the set (`shape_in_set`).
    fn shape_in(&mut self, shape: ir::Value, shapes: &[u32]) -> ir::Value {
        let word = if self.raw_lane(quench_runtime::staged::machine::Staged::hand_emit(), shape) == Lane::I32 {
            shape
        } else {
            self.narrow(shape)
        };
        let tag = quench_runtime::staged::ic::SYMBOLIC_SHAPE;
        let (guessed, known): (Vec<u32>, Vec<u32>) =
            shapes.iter().partition(|shape| *shape & tag != 0);
        let mut member =
            (!known.is_empty()).then(|| super::super::shape_in_set(self.builder, word, &known));
        for shape in guessed {
            let symbol = self.word(EmitImm::Shape(shape & !tag));
            let symbol = self.narrow(symbol);
            let same = self.raw_compare(quench_runtime::staged::machine::Staged::hand_emit(), Relation::Equal, word, symbol);
            member = Some(match member {
                Some(member) => self.or(member, same),
                None => same,
            });
        }
        member.expect("a shape set is non-empty")
    }
    fn number_truthy(&mut self, bits: ir::Value) -> ir::Value {
        let number = self.raw_unary(quench_runtime::staged::machine::Staged::hand_emit(), Unary::Bitcast(Lane::F64), bits);
        numbers::number_truthy(self, number)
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
        self.branch_if(quench_runtime::staged::machine::Staged::hand_emit(), cond, (passed, &[]), (miss, &[]));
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
        fold::constant(&self.builder.func.dfg, cond).map(|bits| bits != 0)
    }
    fn table(&mut self, table: Table) -> ir::Value {
        match table {
            Table::PropertyValues => match (self.property_values, self.payload) {
                (Some(base), _) => base,
                (None, Some(payload)) => {
                    super::super::super::emit_js_property_values(self.builder, payload).0
                }
                (None, None) => panic!("an operation addressing the arena has its base"),
            },
            // The table is a static that never moves; in-process code embeds its address.
            Table::Layouts => {
                self.constant(quench_runtime::tier_surface::layouts::table_base() as u64)
            }
        }
    }
    /// The walk unrolled up to the tier's bound; a longer chain is undecided, for the caller's
    /// residual.
    fn walk_prototypes(
        &mut self,
        records: ir::Value,
        object: ir::Value,
        target: ir::Value,
        max_depth: u32,
    ) -> (ir::Value, ir::Value) {
        let links = max_depth.min(crate::compiled::tier_policy::PROTOTYPE_UNROLL_LINKS);
        quench_runtime::staged::object::walk_prototypes(self, records, object, target, links)
    }
}
