//! A lane record's decoder fields (`LaneFields`), and the flag constants the record's instances fix.

use quench_runtime::staged::Arenas;
use super::*;

/// A lane record read as the staged decoder's fields (`staged::Fields`), its opcode the
/// handler's const generic. The lane admits a register-defining record only without result flags
/// (a returning one takes `returning_handler`), so its `a` is the result register as it is.
#[derive(Clone, Copy)]
pub(super) struct LaneFields<'a, const OP: u16, const FLAG: u8 = FLAG_UNREAD>(
    pub(super) &'a LaneInstruction,
);

impl<const OP: u16, const FLAG: u8> LaneFields<'_, OP, FLAG> {
    // A chain's absent fourth link (`staged::NO_LINK`) names no opcode; its untaken branch still
    // names this constant, so it stands for `Nop` there.
    pub(super) const OPCODE: Op = match Op::from_index(OP as usize) {
        Some(op) => op,
        None if OP == quench_runtime::staged::NO_LINK => quench_runtime::staged::NO_LINK_OP,
        None => panic!("no such opcode"),
    };
    pub(super) const FLAG_ROLE: bool = matches!(
        Self::OPCODE.immediate_role(),
        quench_runtime::bytecode::ImmediateRole::BooleanFlag
    );
    pub(super) const REGISTER_B: bool = Self::OPCODE
        .field_layout(quench_runtime::bytecode::InstructionField::B)
        .is_register_field();
    pub(super) const REGISTER_C: bool = Self::OPCODE
        .field_layout(quench_runtime::bytecode::InstructionField::C)
        .is_register_field();
    pub(super) const RESULT_A: bool = matches!(
        Self::OPCODE.field_layout(quench_runtime::bytecode::InstructionField::A),
        quench_runtime::bytecode::FieldLayout::ResultRegister
    );
    pub(super) const REGISTER_A: bool = Self::OPCODE
        .field_layout(quench_runtime::bytecode::InstructionField::A)
        .is_register_field();
    /// A call whose immediate carries eval flags: in a lane record those bits are the lane's own
    /// result marks (`ImmediateLayout::LANE_CALL_RESULT_UNUSED_FLAG`, `_AWAITED_FLAG`), since no
    /// eval call runs as a lane call (`call_fits_in_lane`).
    pub(super) const CALL_MARKS: bool = matches!(
        Self::OPCODE.immediate_layout(),
        quench_runtime::bytecode::ImmediateLayout::CallWindowWithEvalFlags
            | quench_runtime::bytecode::ImmediateLayout::SingleArgumentCallWindowWithEvalFlags
    );
}

impl<const OP: u16, const FLAG: u8> quench_runtime::staged::Fields for LaneFields<'_, OP, FLAG> {
    #[inline]
    fn op(self) -> Op {
        // A constant of the instantiation, so the decode's match folds to the one arm.
        Self::OPCODE
    }
    #[inline]
    fn result_register(self) -> Register {
        Register::from_raw(self.0.a)
    }
    #[inline]
    fn register_a(self) -> Register {
        Register::from_raw(self.0.a)
    }
    #[inline]
    fn register_b(self) -> Register {
        Register::from_raw(self.0.b)
    }
    #[inline(always)]
    fn boolean_field(self, field: quench_runtime::bytecode::InstructionField) -> Option<bool> {
        if const { Self::OPCODE.is_truthiness_jump() } && field == quench_runtime::bytecode::InstructionField::B {
            match FLAG {
                FLAG_SET => return Some(true),
                FLAG_CLEAR => return Some(false),
                _ => {}
            }
        }
        self.wide().boolean_field(field)
    }
    #[inline(always)]
    fn constant(self, _: quench_runtime::staged::DecodeContext<'_>) -> Option<Constant> {
        Some(Constant::untyped(self.0.constant()))
    }
    #[inline(always)]
    fn wide(self) -> WideInstruction {
        let a = self.wide_a();
        self.assert_fields_fit(a);
        let (b, c) = self.wide_operands();
        WideInstruction::new(self.op(), a, b, c, self.wide_imm())
    }
}

/// `generated_row`'s `FLAG`: a row whose immediate is a boolean flag (`ImmediateRole::BooleanFlag`) reads it
/// from the record until its first run, which requickens the record to the instantiation of its flag
/// (`FLAG_CLEAR`, `FLAG_SET`), so the flag is a static operand the row folds (an increment and a
/// decrement are two handlers of one row). Truth jumps bind field B the same way, leaving the
/// jump immediate intact. For other generated rows, `FLAG_SET` states a fact the view
/// proved of the record's immediate: its high half is zero (`row_near`).
pub(crate) const FLAG_UNREAD: u8 = 0;
pub(crate) const FLAG_CLEAR: u8 = 1;
pub(crate) const FLAG_SET: u8 = 2;
/// `generated_row`'s `FLAG` for a by-name load (`NameLoad`) whose first run resolved its name to a
/// native an internal name stands for (`NameRead::Native`).
pub(crate) const FLAG_NAME_NATIVE: u8 = 3;
/// `FLAG` of a by-name load resolved to the global `undefined` (`NameBinding::Undefined`).
pub(crate) const FLAG_NAME_UNDEFINED: u8 = 4;
/// `FLAG` of a by-name load resolved to the global object's own data field its record's hint
/// names (`NameRead::Field`).
pub(crate) const FLAG_NAME_GLOBAL: u8 = 5;
/// `FLAG` of a by-name load resolved to an intrinsic name (`NameRead::Intrinsic`).
pub(crate) const FLAG_NAME_INTRINSIC: u8 = 6;
/// `FLAG` of a by-name load a probe settled onto the global object's own data field its record's
/// hint names, in a scope that may declare the name (`settle_name_record`): as `FLAG_NAME_GLOBAL`,
/// but a refresh checks the scopes' declarations first (`global_name_refresh_miss`, `SCOPED`).
pub(crate) const FLAG_NAME_GLOBAL_SCOPED: u8 = 7;
/// `FLAG` of a by-name load of a declared global lexical name: its record's hint locates the binding by
/// index (`NameRead::Lexical`), which a refresh of a global name requickens to (`global_name_refresh_miss`).
/// Subsumes the hand `lane_load_name_lexical`, whose fast read is this row's `global_read`.
pub(crate) const FLAG_NAME_LEXICAL: u8 = 16;
/// `FLAG` of a `StringCaseIndex` record its tier filtered (`string_case_filter::specialize`): the row
/// answers from the filter the record's operand names. Not a flag role, so its immediate is whole.
pub(crate) const FLAG_CASE_FILTER: u8 = 8;
/// `FLAG` of a local-access record of a plain slot (`plain_frame_local`) in an environment window's
/// function (`specialize_environment_window`): its immediate names the window's register base above
/// its slot (`staged::window_base`). In a window activation's run the row reads the window's locals;
/// in a frame's run, the frame's own locals, as an unflagged plain record does. Of a count record of a window
/// function that reads only the values passed: the row answers its activation's count (`window_arguments_count`).
pub(crate) const FLAG_WINDOW: u8 = 9;
/// `FLAG` of a by-name load or store, or a closure, in a window activation whose names resolve through its
/// scope (`ScopeReads`): the row reads or writes the scope's binding first, and any miss takes the general step.
pub(crate) const FLAG_SCOPE: u8 = 10;
/// `FLAG` of an environment-local store in such a window whose environment holds the local.
pub(crate) const FLAG_SCOPE_ENVIRONMENT: u8 = 11;
/// `FLAG` of a closure in a window activation whose names do not resolve through its scope.
pub(crate) const FLAG_WINDOW_CLOSURE: u8 = 12;
/// `FLAG` of a by-name load whose scope the compiler left open (an eval's code, or a function with an eval of
/// its own): the row's miss is the probe (`name_probe`), which asks the general path where the name lands and
/// then settles the record (`settle_name_record`).
pub(crate) const FLAG_PROBE: u8 = 13;
/// `FLAG` of a loop site's backward jump (`dispatch_fast::loop_jump_row`): the jump row takes the jump while the
/// site warms up; past that, or out of fuel, the site's body (`loop_jump_miss`) runs.
pub(crate) const FLAG_LOOP: u8 = 14;
/// `FLAG` of a `LoadCapture` whose walk settled on a root binding (`load_capture_walk_miss`): its row decodes
/// the read as a root read (`Operation::rooted`), which the row's reads answer as the walk does.
pub(crate) const FLAG_ROOT: u8 = 15;
/// `FLAG` of a local read of a keeping activation's `arguments` binding that a forwarding call passes on
/// (`CallForwardingArguments` after it): the row answers the unmaterialized marker (`kept_arguments_binding`).
pub(crate) const FLAG_KEPT_MARKER: u8 = 17;
/// `FLAG` of a local read of a keeping activation's `arguments` binding the activation makes into an object
/// at its last read (`KeptArguments::Passes`): the row answers that object (`kept_arguments_binding`).
pub(crate) const FLAG_KEPT_OBJECT: u8 = 18;
/// `FLAG` of a two-operand arithmetic record (`Binary`, `NumericAdd`, `NumericMultiply`) whose operands
/// are both registers (`specialize_register_operands`): the row reads them without testing their tags.
pub(crate) const FLAG_REGISTERS: u8 = 19;
/// `LaneFields`' `FLAG` for a record whose row completes its result itself (`returning_row`).
pub(crate) const FLAG_COMPLETING: u8 = 20;
/// `FLAG` of a two-operand arithmetic record (`Binary`, `NumericAdd`) whose `a` names a numeric local target's
/// frame slot: the row computes into that register number, moves the value to the slot and puts the register
/// back (`numeric_local_slot`, as `Vm::run_row_completed`). Other rows' `FLAG`s are site facts (21 is `HELD_OTHER_THIS`).
pub(crate) use quench_runtime::staged::helpers::requicken::FLAG_LOCAL_RESULT;
/// `FLAG` of an element write record whose row rests on the ordinary-elements proof of its array
/// (`Proved<OrdinaryElements>`, `space::INTEGRITY`): the row also adds elements (`ElementFrame::rests_on_ordinary`).
pub(crate) const FLAG_ORDINARY: u8 = 152;
/// `FLAG` keying the placed row form of an object allocation record. The placement's
/// action is not a flag: the row reads the record's proof from its view (`LaneView::placed_at`) and applies it through
/// `Vm::place_allocated`. Past every own-site value (at most 120) and below the comparison flags (200).
pub(crate) const FLAG_PLACED: u8 = 150;
pub(crate) const fn local_result_site(op: u16, flag: u8) -> bool {
    flag == FLAG_LOCAL_RESULT
        && (op == quench_runtime::bytecode::index::BINARY
            || op == quench_runtime::bytecode::index::NUMERIC_ADD)
}

/// Whether opcode `op`'s lane handler is its staged row (`generated_row`): a row that falls through,
/// of the flow family or one the catalog marks `ROW_HANDLER`. Derived from the catalog, so a row
/// that joins gets its handler with no line written here.
/// Whether opcode `op`'s row defines the carried accumulator: its record's `a` is its result
/// register, and its miss takes the general step, which carries the result on
/// (`Carried::stepped`). A capture read's miss walks the scopes and requickens its record to
/// handlers that carry none, and a local row defines none.
pub(crate) const fn row_produces(op: Op) -> bool {
    matches!(
        op.field_layout(quench_runtime::bytecode::InstructionField::A),
        quench_runtime::bytecode::FieldLayout::ResultRegister
    ) && !matches!(op.staged(), Some(quench_runtime::bytecode::Decoder::Local))
        && matches!(
            quench_runtime::staged::miss(op),
            quench_runtime::staged::Miss::General
        )
}

pub(crate) const fn admits_row(op: Op) -> bool {
    // A suspension point's lane handler is its suspension row (`generator_yields::suspend_handler`),
    // which parks the activation: the general step it would miss to cannot suspend in place.
    !op.traits().has(quench_runtime::bytecode::Traits::SUSPENDS)
        && (matches!(
            op.control_flow_layout(),
            quench_runtime::bytecode::ControlFlowLayout::Fallthrough
        ) || returns_raw_row(op))
        && (matches!(op.staged(), Some(quench_runtime::bytecode::Decoder::Flow))
            || op
                .traits()
                .has(quench_runtime::bytecode::Traits::ROW_HANDLER))
}

/// Whether opcode `op` is a raw return's terminal row (`staged::raw_representation` on a `Terminal`
/// flow): its `Return` completes the Wasm activation through `Frame::return_raw`, so the row runs in the
/// lane with no hand handler. A JavaScript `Return` is not one: its completion is `Frame::ret`, and its miss `return_general_in_lane`.
pub(crate) const fn returns_raw_row(op: Op) -> bool {
    matches!(
        op.control_flow_layout(),
        quench_runtime::bytecode::ControlFlowLayout::Terminal
    ) && quench_runtime::staged::raw_representation(op)
}

impl<const OP: u16, const FLAG: u8> LaneFields<'_, OP, FLAG> {
    /// The `a` field of the decode: a flagged record's register, its flags stripped where its row reads the
    /// register alone.
    #[inline(always)]
    fn wide_a(self) -> u16 {
        if const {
            FLAG == super::super::SINK_SITE
                || FLAG == FLAG_COMPLETING
                || local_result_site(OP, FLAG)
                || (OP == super::super::FIELD_LEAF_READ && super::super::returning_field_site(FLAG))
        } {
            self.0.a & quench_runtime::bytecode::REGISTER_MASK
        } else {
            self.0.a
        }
    }

    /// Tells the optimizer the register fields fit (`fields_fit_in_lane`): flagged records are stripped here
    /// or missed first.
    #[inline(always)]
    fn assert_fields_fit(self, a: u16) {
        // SAFETY: registers fit (`fields_fit_in_lane`); flagged records are stripped here or missed first.
        unsafe {
            // Past the flags its layout allows, a result is a register (a call's row decodes its return).
            if Self::RESULT_A {
                std::hint::assert_unchecked(
                    a & !Self::OPCODE.result_layout().allowed_flags()
                        <= quench_runtime::bytecode::REGISTER_MASK,
                )
            } else if Self::REGISTER_A {
                std::hint::assert_unchecked(a <= quench_runtime::bytecode::REGISTER_MASK)
            }
            if Self::REGISTER_B {
                std::hint::assert_unchecked(self.0.b <= quench_runtime::bytecode::REGISTER_MASK)
            }
            if Self::REGISTER_C {
                std::hint::assert_unchecked(self.0.c <= quench_runtime::bytecode::REGISTER_MASK)
            }
        }
    }

    /// The immediate of the decode, by the flag's role and the site fact.
    #[inline(always)]
    fn wide_imm(self) -> u32 {
        // A flag the compiler writes is 0 or 1; any other word reads as set, so the flag's decode
        // is the one test.
        match (Self::FLAG_ROLE, FLAG) {
            (true, FLAG_CLEAR) => 0,
            (true, FLAG_SET) => 1,
            (true, _) => self.0.imm().min(1),
            // The view proved the immediate's high half zero (`row_near`): a capture of the running
            // function's own scope, whose depth then folds.
            (false, FLAG_SET) if !Self::OPCODE.is_truthiness_jump() => self.0.imm() & u32::from(u16::MAX),
            // A lane call's result marks are no eval flags: the decode reads the window alone.
            (false, _) if Self::CALL_MARKS => {
                self.0.imm()
                    & !(quench_runtime::bytecode::ImmediateLayout::LANE_CALL_RESULT_UNUSED_FLAG
                        | quench_runtime::bytecode::ImmediateLayout::LANE_CALL_RESULT_AWAITED_FLAG)
            }
            (false, _) => self.0.imm(),
        }
    }

    /// The `b` and `c` fields of the decode. Both operands of a two-operand arithmetic row the view proved
    /// registers (`FLAG_REGISTERS`) keep only their payloads, so the decode's operand kind tests fold.
    #[inline(always)]
    fn wide_operands(self) -> (u16, u16) {
        if FLAG == FLAG_REGISTERS {
            (
                self.0.b & quench_runtime::bytecode::Operand::PAYLOAD_MASK,
                self.0.c & quench_runtime::bytecode::Operand::PAYLOAD_MASK,
            )
        } else {
            (self.0.b, self.0.c)
        }
    }
}

/// Keep the non-selected branches out of rustc's monomorphization graph.
/// Use the table only at the generic definition, never at each handler.
macro_rules! static_cases {
    ($key:expr; $($pattern:pat $(if $guard:expr)? => $body:expr,)+ ; $fallback:expr) => {
        $(if const { matches!($key, $pattern $(if $guard)?) } { $body } else)+ { $fallback }
    };
}
pub(super) use static_cases;

impl<const OP: u16, const FLAG: u8> LaneFields<'_, OP, FLAG> {
    /// A lane's name proof lives in the frame, so its decoder takes unit.
    #[inline(always)]
    pub(super) fn decode(self) -> Option<Operation<u64, ()>> {
        use quench_runtime::bytecode::Decoder as D;
        use quench_runtime::staged::{DecodeContext, Fields};
        static_cases! { Self::OPCODE.staged();
            Some(D::Flow) => Operation::decode_flow(self, DecodeContext::EMPTY),
            Some(D::CountedLoop) => Operation::decode(self.wide(), DecodeContext::EMPTY),
            Some(D::Local) => Operation::decode_local(self.wide()),
            Some(D::Value) => Operation::decode_value(self.wide()),
            Some(D::Generic) => Operation::decode_generic(self.wide()),
            Some(D::WasmInt) => Operation::decode_wasm_int(self.wide()),
            Some(D::WasmJump) => Operation::decode_wasm_jump(self.wide()),
            Some(D::Names) => Operation::decode_names(self.wide()),
            Some(D::Element) => Operation::decode_element(self.wide()),
            Some(D::WasmFloat) => Operation::decode_wasm_float(self.wide()),
            Some(D::WasmState) => Operation::decode_wasm_state(self, DecodeContext::EMPTY),
            Some(D::WasmMemory) => Operation::decode_wasm_access(self, DecodeContext::EMPTY),
            Some(D::WasmVector) => Operation::decode_wasm_vector(self, DecodeContext::EMPTY),
            Some(D::Property) => Operation::decode_property(self.wide()),
            Some(D::Literal) => Operation::decode_literal(self.wide(), || ()),
            Some(D::Lane) => Operation::decode_lane(self.wide()),
            Some(D::Proved) => Operation::decode_load_name(self.wide(), ()),
            ; None
        }
    }
}

/// A proved prefix can be shorter than the backing after an in-place append.
/// Retire it at the keyed row's unresolved edge so every composition, including
/// fused reads, can bind the new length on its next access.
#[inline(always)]
fn keyed_row<const ACC: u8>(
    stage: &mut Concrete<Arenas>,
    frame: &mut LaneFrame<ACC>,
    operation: Operation<u64, ()>,
) -> Step<u64, LaneControl> {
    let step = quench_runtime::staged::step_keyed(stage, frame, operation);
    // An unresolved step wrote nothing, so the base register still holds the array.
    if let Step::Unresolved = step
        && let (Some(cx), Some(base)) = (frame.element_span, operation.element_base())
    {
        // SAFETY: the row has finished using the running lane's span.
        unsafe { (*cx).proofs.forget_prefix(frame.registers.get(base)) };
    }
    step
}

/// Only the opcode and accumulator select the implementation of a step.
/// Keep the general fallback out of line across all handler instances.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn step_row<const OP: u16, const ACC: u8>(
    stage: &mut Concrete<Arenas>,
    frame: &mut LaneFrame<ACC>,
    operation: Operation<u64, ()>,
) -> Step<u64, LaneControl> {
    use quench_runtime::staged::{self, RowStep as R};
    static_cases! { staged::row_step(LaneFields::<OP>::OPCODE);
        R::Flow => staged::step_flow(stage, frame, operation),
        R::Local => staged::step_local(stage, frame, operation),
        R::Number => staged::step_number(stage, frame, operation),
        R::Value => staged::step_value(stage, frame, operation),
        R::Names => staged::step_names(stage, frame, operation),
        // The property decoder sends deletes to Keyed. Its remaining
        // bytecodes produce exactly one of SetField or GetField.
        R::Property if LaneFields::<OP>::OPCODE.is_field_store() =>
            staged::step_property_of::<staged::op_kind::kind_types::SetField_, _, _>(stage, frame, operation),
        R::Property =>
            staged::step_property_of::<staged::op_kind::kind_types::GetField_, _, _>(stage, frame, operation),
        R::Keyed => keyed_row(stage, frame, operation),
        R::Generic => staged::step_generic(stage, frame, operation),
        R::Literal => staged::step_literal(stage, frame, operation),
        R::Arith => staged::step_arith(stage, frame, operation),
        R::WasmInt => staged::step_wasm_int(stage, frame, operation),
        R::WasmFloat => staged::step_wasm_float(stage, frame, operation),
        R::WasmJump => staged::step_wasm_jump(stage, frame, operation),
        R::WasmState => staged::step_wasm_state(stage, frame, operation),
        R::WasmMemory => staged::step_wasm_access(stage, frame, operation),
        R::WasmVector => staged::step_wasm_vector(stage, frame, operation),
        R::Entry => staged::step_entry(stage, frame, operation),
        // Each decoder produces a single operation kind. The pair runs its own
        // allocation and binary rows after the outer dispatch selects it.
        R::Full if staged::selects_string_case(LaneFields::<OP>::OPCODE) =>
            staged::step_of::<staged::op_kind::kind_types::StringCaseIndex_, _, _>(stage, frame, operation),
        R::Full if staged::super_const_array_family(LaneFields::<OP>::OPCODE) =>
            staged::step_of::<staged::op_kind::kind_types::SuperConstArrayObject2_, _, _>(stage, frame, operation),
        ; staged::step_out_of_line(stage, frame, operation)
    }
}
