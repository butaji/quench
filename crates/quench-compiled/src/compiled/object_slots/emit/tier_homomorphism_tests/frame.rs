//! The register frame of the compiled rows: operands as Cranelift values, reads emitted through `Emit`.

use super::*;

/// A register frame over Cranelift values: registers 0 and 1 hold the operands in the
/// representation the state names, and the row's write of register 2 is kept with its fact. Its
/// reads are `shared::NumberFrame`'s, emitted: an int32 as itself, the binary64 of an int32
/// (`i32_to_f64`), and the int32 of a binary64 as Rust's `as` (saturating, NaN zero), which no
/// generated state reaches.
pub(in crate::compiled_unit_tests) struct EmitNumberFrame {
    pub(in crate::compiled_unit_tests) values: [Option<(ir::Value, Domain)>; 3],
    pub(in crate::compiled_unit_tests) miss: ir::Block,
}

impl EmitNumberFrame {
    fn operand(&self, operand: Operand) -> (ir::Value, Domain) {
        self.values[usize::from(operand.register_index().expect("a register operand"))]
            .expect("an operand register")
    }
}

impl staged::Frame<Emit<'_, '_>> for EmitNumberFrame {
    type Fact = Domain;
    type Control = Edge;

    fn fact(&self, register: Register) -> Domain {
        self.values[usize::from(register)].map_or(Domain::Int32, |(_, fact)| fact)
    }
    fn read(&mut self, _stage: &mut Emit<'_, '_>, register: Register) -> ir::Value {
        self.values[usize::from(register)]
            .expect("a defined register")
            .0
    }
    fn write(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        register: Register,
        word: ir::Value,
        fact: Domain,
    ) {
        self.values[usize::from(register)] = Some((word, fact));
    }
    fn this(&mut self, _stage: &mut Emit<'_, '_>) -> ir::Value {
        unreachable!("Number operations read no this")
    }
    fn define_this(&mut self, _stage: &mut Emit<'_, '_>, _destination: Register, _this: ir::Value) {
        unreachable!("Number operations read no this")
    }
    fn constant(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        _constant: staged::Constant,
    ) -> (ir::Value, Domain) {
        unreachable!("the rows read registers only")
    }
    fn truthiness(&mut self, _stage: &mut Emit<'_, '_>, _register: Register) -> Option<ir::Value> {
        unreachable!("a Number operation decides no truthiness")
    }
    fn branch(&mut self, _stage: &mut Emit<'_, '_>, _condition: ir::Value) -> Edge {
        unreachable!("a Number operation branches nowhere")
    }
    fn jump(&mut self, _stage: &mut Emit<'_, '_>) -> Edge {
        unreachable!("a Number operation jumps nowhere")
    }
    /// The tagged Boolean of `condition`, read by the static predictor's `RelationValue` row
    /// (`ir_predict_tests.rs`); the agreement test runs no such row.
    fn boolean(&mut self, stage: &mut Emit<'_, '_>, condition: ir::Value) -> (ir::Value, Domain) {
        let yes = stage.constant(quench_runtime::Value::TRUE.to_bits());
        let no = stage.constant(quench_runtime::Value::FALSE.to_bits());
        (stage.select(condition, yes, no), Domain::Int32)
    }
}

impl staged::GlobalFrame<Emit<'_, '_>> for EmitNumberFrame {}

impl staged::EnvironmentFrame<Emit<'_, '_>> for EmitNumberFrame {}
impl staged::HostStepFrame<Emit<'_, '_>> for EmitNumberFrame {}
impl staged::CallFrame<Emit<'_, '_>> for EmitNumberFrame {}
impl staged::PropertyFrame<Emit<'_, '_>> for EmitNumberFrame {
    type Plans = staged::NoPlans;
    fn plans(&self) -> staged::NoPlans {
        staged::NoPlans
    }
}
impl staged::ElementFrame<Emit<'_, '_>> for EmitNumberFrame {}

impl staged::AllocationFrame<Emit<'_, '_>> for EmitNumberFrame {}

impl staged::ArithFrame<Emit<'_, '_>> for EmitNumberFrame {
    type Number = staged::Proven<ir::Value>;
    fn int_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
        _miss: ir::Block,
    ) -> Option<Int32<ir::Value>> {
        let word = match self.operand(operand) {
            (word, Domain::Int32) => word,
            (word, Domain::Float64) => quench_runtime::staged::emit_stage_rules::unary(
                stage,
                Unary::ToSignedSaturating(Lane::I32),
                word,
            ),
        };
        Some(Int32::by_fact(Held::pinned(word, Pinned::int32())))
    }
    fn number_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
        _miss: ir::Block,
    ) -> Option<Float64<ir::Value>> {
        let word = match self.operand(operand) {
            (word, Domain::Int32) => stage.i32_to_f64(word),
            (word, Domain::Float64) => word,
        };
        Some(Float64::by_fact(Held::pinned(word, Pinned::float64())))
    }
    fn prove_number(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        register: Register,
        _miss: ir::Block,
    ) -> Option<Self::Number> {
        let (word, _) = self.operand(Operand::register(register));
        Some(staged::Proven::of(word))
    }
    /// An int32 register is a proven int32 (only `IntCase`, a row of the static predictor, asks).
    fn held_int(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        operand: Operand,
    ) -> Option<Int32<ir::Value>> {
        let (word, domain) = self.operand(operand);
        (domain == Domain::Int32).then(|| Int32::by_fact(Held::pinned(word, Pinned::int32())))
    }
    fn miss(&self) -> ir::Block {
        self.miss
    }
    fn int_fact(&self) -> Domain {
        Domain::Int32
    }
    fn number_fact(&self) -> Domain {
        Domain::Float64
    }
}

impl staged::NumericFrame<Emit<'_, '_>> for EmitNumberFrame {}
