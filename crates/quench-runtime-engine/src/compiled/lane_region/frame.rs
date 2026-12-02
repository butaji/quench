//! The lane specializer's register frame: `staged` register operations over the SSA homes.
use super::*;
use crate::compiled::regions;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::{Float64, Int32};
#[path = "frame_call_out.rs"]
pub(crate) mod call_out;
#[path = "frame_calls.rs"]
pub(crate) mod calls;
#[path = "frame_operands.rs"]
pub(crate) mod operands;
#[path = "frame_truthiness.rs"]
pub(crate) mod truthiness;
pub(crate) use operands::{
    held_long, number_word, operand_int, operand_long, operand_number, operand_to_int32,
    register_int_value, register_number_value,
};
use truthiness::register_truthiness;

#[path = "frame/stage.rs"]
mod stage;

/// The lane's register file.
pub(crate) const FRAME: quench_runtime::staged::Access =
    quench_runtime::staged::Region::Frame.mutable();

/// The control edges a `step` transfers to, and the exit a value's cell truthiness leaves at.
#[derive(Clone, Copy)]
pub(crate) enum Edges {
    /// A value operation: no control transfer.
    Value,
    /// A value operation whose operand proofs and guards leave at `miss`.
    ValueGuarded { miss: ir::Block },
    /// The jump target and the following instruction; a value's cell truthiness leaves at
    /// `miss`.
    Branch {
        target: ir::Block,
        following: ir::Block,
        miss: ir::Block,
    },
    /// The jump target, which the lowering continues at itself.
    Jump,
}

/// What a step's slow cases need of the lowering, where it made them: a call-out's record, a
/// capture access's reach.
#[derive(Clone, Copy, Default)]
pub(crate) struct Sites<'a> {
    pub(crate) call_out: Option<&'a call_out::CallOutSite>,
    pub(crate) capture: Option<&'a super::captures::CaptureSite>,
    /// The Stable `prototype` link of an `instanceof`'s constructor (`Lowering::hold_instanceof`).
    pub(crate) prototype: Option<u32>,
}

/// The lane specializer's register frame (`quench_runtime::staged::Frame`): the SSA homes and the facts
/// `State` keeps, with the stage's builder emitting each operation's IR.
pub(crate) struct EmitFrame<'a> {
    pub(crate) registers: &'a mut Registers,
    pub(crate) written: &'a mut quench_runtime::dataflow::BitSet,
    pub(crate) state: &'a mut State,
    pub(crate) edges: Edges,
    pub(crate) constants: &'a [quench_runtime::bytecode::Constant],
    /// The entry's `this` binding, where the lowering has entry facts.
    pub(crate) this: Option<Variable>,
    /// Whether this region may read or write the activation's local slots
    /// (`JsStepDispatch::native_locals`); a numeric region's activation has none.
    pub(crate) locals: bool,
    /// The running body's dispatch payload, which semantic helpers take.
    pub(crate) payload: ir::Value,
    /// The helper table a callout addresses.
    pub(crate) helpers: LaneHelpers,
    /// The poll instructions a fault-polling body records for later patching.
    pub(crate) polls: &'a mut smallvec::SmallVec<[ir::Inst; INLINE_EFFECT_EDGES]>,
    /// The heap identities the emitted code names (`FoldedRoots::embed_heap_identity`).
    pub(crate) roots: &'a mut quench_runtime::folded_roots::FoldedRoots,
    /// The Number return edges, joined at the end of the body.
    pub(crate) number_returns: &'a mut smallvec::SmallVec<[NumberReturn; 1]>,
    /// What a named field access is proved under (`PropertyFrame`); none for any other step.
    pub(crate) fields: Option<super::frame_fields::FieldFacts<'a>>,
    /// The record a call-out calls for, where the lowering made one (`call_outs`).
    pub(crate) call_out: Option<&'a call_out::CallOutSite>,
    /// The view of a loop's hoisted dense array the element row reads through, proved at the loop's
    /// entering edge (`ElementFrame::kept_view`).
    pub(crate) held: Option<super::frame_elements::Held>,
    /// Whether a read through `held` leaves at a hole or past the backing instead of calling
    /// the VM's read, whose call would spill every value live across the loop.
    pub(crate) hole_leaves: bool,
    /// Whether no operation of the unit may move an array's backing or the record table
    /// (`fixed_arrays`), so the table's base word is read-only.
    pub(crate) arrays_fixed: bool,
    /// The call or return a step of the call family runs for (`call_frames`).
    pub(crate) site: Option<super::call_frames::Site<'a>>,
    /// Whether the call `call_entry` last planned passes arguments proved to have its callee's proven entry's
    /// parameter types (`call_frames::EmitFrame::arguments_proven`), which `call_enter` reads.
    pub(crate) proven_arguments: std::cell::Cell<bool>,
    /// Whether that call reads its closure and captures from the callee's bound words (`DirectCallee::bound`).
    pub(crate) rebinds: std::cell::Cell<bool>,
    /// Where the code holds the lane's `this` trust (`VmFacts::this_trusted`): set once a call's bound
    /// `this` is guarded a direct object (`CallFrame::call_this_bound`, `StableFacts::this_trust`).
    pub(crate) this_trust: Option<&'a mut bool>,
    /// What a capture access reaches, where the lowering made it (`captures`).
    pub(crate) capture: Option<&'a super::captures::CaptureSite>,
    /// Whether an IsHTMLDDA object can exist (`VmFacts::html_dda`).
    pub(crate) html_dda: bool,
    /// The compiling VM's thresholds (`VmFacts::tiers`).
    pub(crate) tiers: &'static super::super::tier_policy::Tiers,
    /// The Stable `prototype` link of the step's `instanceof` constructor.
    pub(crate) prototype: Option<u32>,
    /// The region's entry proofs, whose object record table a prototype walk addresses where the
    /// step carries no field facts.
    pub(crate) table_entry: Option<&'a Entry>,
}

/// The address of the activation's local `slot` (`JsStepDispatch::native_locals`), which an
/// instruction or a handler's entry reads or writes.
pub(crate) fn local_slot_address(
    builder: &mut FunctionBuilder<'_>,
    payload: ir::Value,
    slot: u16,
) -> ir::Value {
    let locals = super::super::emit_js_payload_word(
        builder,
        payload,
        std::mem::offset_of!(super::super::JsStepDispatch, head.native_locals),
    );
    emit(builder).raw_binary_imm(
        Binary::Add,
        locals,
        i64::from(slot) * std::mem::size_of::<Value>() as i64,
    )
}

/// `register`'s int32 view (`Registers::int`).
#[inline(always)]
pub(crate) fn register_int(
    builder: &mut FunctionBuilder<'_>,
    registers: &mut Registers,
    register: usize,
) -> Variable {
    *registers.int[register].get_or_insert_with(|| builder.declare_var(types::I32))
}

/// `register`'s 64-bit integer view (`Registers::long`).
#[inline(always)]
pub(crate) fn register_long(
    builder: &mut FunctionBuilder<'_>,
    registers: &mut Registers,
    register: usize,
) -> Variable {
    *registers.long[register].get_or_insert_with(|| builder.declare_var(types::I64))
}

/// `register`'s float64 view (`Registers::float`).
#[inline(always)]
pub(crate) fn register_float(
    builder: &mut FunctionBuilder<'_>,
    registers: &mut Registers,
    register: usize,
) -> Variable {
    *registers.float[register].get_or_insert_with(|| builder.declare_var(types::F64))
}

/// `register`'s tagged bits, materializing them from its unboxed view where needed.
#[inline(always)]
pub(crate) fn register_tagged(
    builder: &mut FunctionBuilder<'_>,
    registers: &mut Registers,
    state: &mut State,
    register: Register,
) -> ir::Value {
    let index = usize::from(register);
    let fact = state.values[index];
    let mut current = fact.tagged.current();
    if let TaggedView::Value(value) = fact.tagged {
        if defined_here(builder, value) {
            return value;
        }
        // A word made in another block may be a sibling path's, which this block does not see: a tagged
        // register's variable is its view everywhere, an unboxed one boxes its word again here.
        current = fact.value.representation == Representation::Tagged;
    }
    if !current {
        let bits = super::number_domains::box_unboxed(
            builder,
            registers,
            fact.value.representation,
            index,
        );
        builder.def_var(registers.tagged[index], bits);
        state.values[index].tagged = TaggedView::Value(bits);
        return bits;
    }
    let bits = builder.use_var(registers.tagged[index]);
    state.values[index].tagged = TaggedView::Value(bits);
    bits
}

/// Whether `value` is defined in the block the builder is in: there it dominates every later use.
fn defined_here(builder: &FunctionBuilder<'_>, value: ir::Value) -> bool {
    let block = match builder.func.dfg.value_def(value) {
        ir::ValueDef::Result(inst, _) => builder.func.layout.inst_block(inst),
        ir::ValueDef::Param(block, _) => Some(block),
        ir::ValueDef::Union(..) => None,
    };
    block.is_some() && block == builder.current_block()
}

/// `register`'s word in its fact's representation.
#[inline(always)]
pub(crate) fn register_read(
    builder: &mut FunctionBuilder<'_>,
    registers: &mut Registers,
    state: &mut State,
    register: Register,
) -> ir::Value {
    let index = usize::from(register);
    match state.values[index].value.representation {
        Representation::Tagged => register_tagged(builder, registers, state, register),
        Representation::Int32 => {
            let variable = register_int(builder, registers, index);
            builder.use_var(variable)
        }
        Representation::Int64 => {
            let variable = register_long(builder, registers, index);
            builder.use_var(variable)
        }
        Representation::Float64 => {
            let variable = register_float(builder, registers, index);
            builder.use_var(variable)
        }
    }
}

/// Define `register` with `value` and `fact`, retiring the proofs it carried.
#[inline(always)]
// HAND-WRITTEN [emits machine code by hand]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(crate) fn register_define(
    builder: &mut FunctionBuilder<'_>,
    registers: &mut Registers,
    written: &mut quench_runtime::dataflow::BitSet,
    state: &mut State,
    register: Register,
    value: ir::Value,
    mut fact: RegisterFact,
) {
    let index = usize::from(register);
    written.insert(index);
    let variable = match fact.value.representation {
        Representation::Tagged => registers.tagged[index],
        Representation::Int32 => register_int(builder, registers, index),
        Representation::Int64 => register_long(builder, registers, index),
        Representation::Float64 => register_float(builder, registers, index),
    };
    // Each representation has its own variable (`Registers`), so a value whose lane disagrees with
    // the fact cannot be stored there: the body's accounting missed a path and is declined
    // (`note_mismatch`, `lower`). The value is converted only so the builder stays well-formed for
    // the rest of the discarded lowering.
    let expected = match fact.value.representation {
        Representation::Tagged | Representation::Int64 => types::I64,
        Representation::Int32 => types::I32,
        Representation::Float64 => types::F64,
    };
    let actual = builder.func.dfg.value_type(value);
    let value = if actual == expected {
        value
    } else {
        super::note_mismatch();
        match (actual.is_int(), expected.is_int()) {
            (true, true) if actual.bits() > expected.bits() => {
                builder.ins().ireduce(expected, value)
            }
            (true, true) => builder.ins().uextend(expected, value),
            (false, true) => builder.ins().fcvt_to_sint_sat(expected, value),
            (true, false) => builder.ins().fcvt_from_sint(types::F64, value),
            (false, false) => builder.ins().fpromote(expected, value),
        }
    };
    builder.def_var(variable, value);
    if fact.value.representation == Representation::Tagged {
        fact.tagged = TaggedView::Value(value);
    }
    state.values[index] = fact;
    state.proofs.homed.remove(index);
    state.proofs.headers[index] = None;
    state
        .proofs
        .layouts
        .retain(|(owner, _), _| *owner != Some(register));
    state.proofs.receivers.remove(&register);
    state.proofs.kept_shapes.remove(&register);
    state
        .proofs
        .fields
        .retain(|field| field.owner != Some(register));
    state.proofs.typed.retain(|view| view.register != register);
}

/// `source`'s value into `destination`, with every fact proved of it.
#[inline(always)]
pub(crate) fn register_copy(
    builder: &mut FunctionBuilder<'_>,
    registers: &mut Registers,
    written: &mut quench_runtime::dataflow::BitSet,
    state: &mut State,
    destination: Register,
    source: Register,
) -> ir::Value {
    let source_index = usize::from(source);
    let fact = state.values[source_index];
    let value = register_read(builder, registers, state, source);
    let tagged = (fact.tagged.current() && fact.value.representation != Representation::Tagged)
        .then(|| register_tagged(builder, registers, state, source));
    let header = state.proofs.headers[source_index];
    let receiver = state.proofs.receivers.contains(&source);
    let kept = state.proofs.kept_shapes.get(&source).copied();
    let layouts: Vec<_> = state
        .proofs
        .layouts
        .iter()
        .filter_map(|((owner, shape), projection)| {
            (*owner == Some(source)).then_some((*shape, *projection))
        })
        .collect();
    let fields: smallvec::SmallVec<[_; INLINE_FIELD_BINDINGS]> = state
        .proofs
        .fields
        .iter()
        .filter(|field| field.owner == Some(source))
        .map(|field| FieldValue {
            owner: Some(destination),
            ..*field
        })
        .collect();
    let typed: smallvec::SmallVec<[_; 2]> = state
        .proofs
        .typed
        .iter()
        .filter(|view| view.register == source)
        .map(|view| super::TypedProof {
            register: destination,
            ..*view
        })
        .collect();
    register_define(builder, registers, written, state, destination, value, fact);
    if let Some(bits) = tagged {
        builder.def_var(registers.tagged[usize::from(destination)], bits);
        state.values[usize::from(destination)].tagged = TaggedView::Value(bits);
    }
    state.proofs.headers[usize::from(destination)] = header;
    state.proofs.set_readable(
        usize::from(destination),
        state.proofs.readable.contains(source_index),
    );
    for (shape, projection) in layouts {
        state
            .proofs
            .layouts
            .insert((Some(destination), shape), projection);
    }
    if receiver {
        state.proofs.receivers.insert(destination);
    }
    if let Some(shape) = kept {
        state.proofs.kept_shapes.insert(destination, shape);
    }
    state.proofs.fields.extend(fields);
    state.proofs.typed.extend(typed);
    value
}

impl quench_runtime::staged::NumericFrame<Emit<'_, '_>> for EmitFrame<'_> {
    // HAND-WRITTEN [Operation Binary]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    /// A row the VM's operator answers (`Operation::Binary`, `Unary`) takes the VM's step: `vm_step`
    /// calls the helper where the lowering made the record a call-out site, and leaves at the miss
    /// edge where it made none. Answering `false` left the row `Unresolved`, which a lane body ran as no
    /// instruction at all: `10 ** (b + 1)` returned its result register's last value.
    fn general_operators(&self) -> bool {
        true
    }

    /// A register's tagged bits, or an immediate constant's.
    fn operand_word(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: quench_runtime::bytecode::Operand,
    ) -> Option<ir::Value> {
        use quench_runtime::bytecode::OperandKind;
        match operand.kind()? {
            OperandKind::Register => Some(register_tagged(
                stage.builder,
                self.registers,
                self.state,
                operand.register_index()?,
            )),
            OperandKind::Constant => {
                let value = self
                    .constants
                    .get(usize::from(operand.payload()))
                    .and_then(super::super::facts::immediate)?;
                Some(stage.raw_const(Lane::I64, value.to_bits() as i64))
            }
            OperandKind::Field | OperandKind::Local => None,
        }
    }

    fn int_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: quench_runtime::bytecode::Operand,
        miss: ir::Block,
    ) -> Option<Int32<ir::Value>> {
        Some(
            operand_int(
                stage.builder,
                self.registers,
                self.state,
                self.constants,
                operand,
                miss,
            )
            .expect("a numeric operand is a register or an immediate"),
        )
    }

    /// A register its facts prove an int32: its int view, whose test (if any) never fails.
    fn held_int(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: quench_runtime::bytecode::Operand,
    ) -> Option<Int32<ir::Value>> {
        let register = operand.register_index()?;
        // Only a register its type proves: `register_int_value` reads it by that fact, with no test.
        quench_runtime::staged::IntFact::of_type(
            self.state.values[usize::from(register)].value.ty,
        )?;
        let miss = quench_runtime::staged::NumericFrame::miss(self);
        Some(register_int_value(
            stage.builder,
            self.registers,
            self.state,
            register,
            miss,
        ))
    }

    fn number_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: quench_runtime::bytecode::Operand,
        miss: ir::Block,
    ) -> Option<Float64<ir::Value>> {
        Some(
            operand_number(
                stage.builder,
                self.registers,
                self.state,
                self.constants,
                operand,
                miss,
            )
            .expect("a numeric operand is a register or an immediate"),
        )
    }

    fn int32_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: quench_runtime::bytecode::Operand,
        miss: ir::Block,
    ) -> Option<Int32<ir::Value>> {
        operand_to_int32(
            stage.builder,
            self.registers,
            self.state,
            self.constants,
            operand,
            miss,
        )
    }

    fn prove_number(
        &mut self,
        stage: &mut Emit<'_, '_>,
        register: Register,
        miss: ir::Block,
    ) -> Option<()> {
        // A register its facts do not prove a Number is taken for an int32, tested once.
        if !self.state.values[usize::from(register)]
            .value
            .ty
            .is_subtype(Type::NUMBER)
        {
            register_int_value(stage.builder, self.registers, self.state, register, miss);
        }
        Some(())
    }

    fn miss(&self) -> ir::Block {
        match self.edges {
            Edges::ValueGuarded { miss } | Edges::Branch { miss, .. } => miss,
            _ => unreachable!("a numeric operation has a miss edge"),
        }
    }

    fn local_miss(&self) -> Option<ir::Block> {
        matches!(self.edges, Edges::ValueGuarded { .. }).then(|| self.miss())
    }

    fn html_dda_possible(&self) -> bool {
        self.html_dda
    }

    fn stable_prototype(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _constructor: Register,
    ) -> Option<ir::Value> {
        self.prototype
            .map(|link| stage.raw_const(Lane::I64, i64::from(link)))
    }

    fn int_fact(&self) -> RegisterFact {
        RegisterFact::definition(Type::INT32, Representation::Int32)
    }

    fn number_fact(&self) -> RegisterFact {
        RegisterFact::definition(Type::NUMBER, Representation::Float64)
    }
}
