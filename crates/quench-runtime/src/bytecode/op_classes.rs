//! Named classes of opcodes and control-flow layouts, each decided once and asked by every
//! analysis that needs it.

use super::{ControlFlowLayout, Decoder, FieldLayout, GenericStep, ImmediateLayout, Op, Traits};

/// Predicates that each read one trait column of the opcode catalog (`Traits`): the body is
/// generated from the column, so no predicate repeats the bit read by hand.
macro_rules! trait_predicates {
    ($($(#[$attr:meta])* $vis:vis $method:ident => $column:ident),+ $(,)?) => {
        impl Op { $(
            $(#[$attr])*
            $vis const fn $method(self) -> bool { self.traits().has(Traits::$column) }
        )+ }
    };
}

trait_predicates! {
    // AUDIT(TOD-2539 #35) open work order (do it, then delete this comment; never delete it unfixed): Generate this family of predicates from the opcodes! trait columns in op_catalog.rs, not hand-written Traits bit reads.
    /// A leaf record that only moves or computes an immediate value.
    pub(crate) is_leaf_value => LEAF_VALUE,
    /// A branch a leaf may hold.
    pub(crate) is_leaf_jump => LEAF_JUMP,
    /// A binary record a leaf admits with register or constant operands.
    pub(crate) is_leaf_binary => LEAF_BINARY,
    /// A record that makes a closure.
    pub makes_closure => MAKES_CLOSURE,
    /// A branch on a binary comparison of two operands.
    pub compares_and_jumps => FUSED_BINARY_JUMP,
    /// A copy of register B into the result register, and nothing else.
    pub copies_register => REGISTER_COPY,
    /// An op whose step binds the frame's `this` (`super()`).
    pub binds_this => BINDS_THIS,
    /// An op an inlined callee's unit holds by its own rewrite or an exit rather than by renaming.
    pub is_unit_rewritten => UNIT_REWRITTEN,
    /// An op whose result may be an arbitrary boxed value (a capture, field, element or global name read).
    pub boxes_result => BOXED_RESULT,
    /// An op that always completes abruptly, raising its operand: no row follows it, and a handler
    /// of its function may take it.
    pub raises => RAISES,
    /// A suspension point: an `await`, or a `yield` (or `yield*`) of a generator.
    pub suspends => SUSPENSION_POINT,
    /// A binary operation whose arithmetic `binary_operator` names.
    pub is_binary_arithmetic => ARITHMETIC_BINARY,
    /// A Number operator row: its double result may stay a raw word (`FUSED_RAW`), and it reads such a result only as a Number.
    pub keeps_raw_number => RAW_NUMBER_RESULT,
    /// An access that reads its object register as an indexed receiver.
    pub(crate) is_indexed_access => INDEXED_RECEIVER,
    /// A store to an indexed element, which a compiled loop lowers in place or leaves.
    pub stores_element => ELEMENT_STORE,
    /// A store to a binding by name.
    pub stores_name => NAME_STORE,
    /// A load of a binding by name.
    pub loads_name => NAME_LOAD,
    /// A read of the activation's passed arguments.
    pub reads_arguments => ARGUMENTS_READ,
    /// A call through a callee register, with a window or a spread array of arguments.
    pub is_ordinary_call => ORDINARY_CALL,
    /// An instruction that captures the current environment: a closure or an environment clone.
    pub captures_environment => ENVIRONMENT_CAPTURE,
    /// A conditional branch on a register's truthiness.
    pub is_truthiness_jump => TRUTHINESS_JUMP,
    /// A load or store of a captured slot.
    pub addresses_capture => CAPTURE_ACCESS,
    /// A load or store of an environment-resident local.
    pub(crate) addresses_env_local => ENV_LOCAL_ACCESS,
    /// A load of a frame-resident local.
    pub loads_frame_local => FRAME_LOCAL_LOAD,
    /// A frame local access that capture layout can move into the environment.
    #[quench_macros::test_visible]
    pub(crate) is_relocatable_local_access => RELOCATABLE_LOCAL,
    /// A check that a record's receiver holds the private member its immediate atom names.
    pub(crate) checks_private_brand => PRIVATE_BRAND_CHECK,
    /// A test of a receiver's constant fields, which its jump branches on.
    pub(crate) tests_held_fields => HELD_FIELDS_TEST,
    /// A read of a rest parameter's kept values: an index read, its length, or a call spreading them.
    pub(crate) reads_rest_values => REST_VALUES_READ,
    /// A read of the length of the activation's passed arguments.
    pub(crate) reads_arguments_length => ARGUMENTS_LENGTH_READ,
    /// An op that resolves a binding name at run time through its scope.
    pub(crate) resolves_name => NAME_RESOLVE,
    /// An op that reads an implicit binding through its scope form.
    pub(crate) reads_scope_binding => SCOPE_BINDING_READ,
    /// An op that deletes, stores, binds `this` or checks a `super()` result through an implicit binding's form.
    pub(crate) updates_implicit_binding => IMPLICIT_BINDING_UPDATE,
    /// An op that makes a closure over the frame or reaches an environment local, so the frame's locals may be captured.
    pub(crate) captures_frame_slots => CAPTURES_FRAME_SLOTS,
    /// A store to a `var` binding that an Annex B block function declares.
    pub(crate) stores_var_binding => STORES_VAR_BINDING,
    /// A load of the frame or environment local slot its immediate names (`LocalSlot`) into its result register; the load counterpart of `LOCAL_SLOT_STORE`.
    pub(crate) loads_local_slot => LOCAL_SLOT_LOAD,
    /// An op whose record holds its i64 and f64 operands and result as raw machine words (the non-GC `*Raw` Wasm rows and a raw return).
    pub(crate) holds_raw_words => RAW_WORD_OPERANDS,
    /// A Wasm row that fills a register run or binds the instance, setting up a function's frame.
    pub(crate) is_wasm_setup => WASM_SETUP_ROW,
}

impl Op {
    /// A JavaScript conditional branch on a value or a binary comparison.
    pub(crate) const fn is_js_conditional_jump(self) -> bool {
        self.is_truthiness_jump() || self.compares_and_jumps()
    }

    /// A general step a b-jit body's helper makes in place (`body_general_step`): one that only continues,
    /// jumps or throws, on the frame's own registers, bindings and environment, with no call, return,
    /// suspension or `this` binding (the catalog's `GenericStep`). The lane's own in-place steps
    /// (`steps_in_lane`) are among them; the rest may replace the frame's environment, which the lane's
    /// own dispatch caches, so only a body, whose helper drops those caches after the step, makes them.
    pub const fn steps_in_body(self) -> bool {
        self.generic_step().is_some()
    }

    /// A general step the lane makes in place: it reads and writes only the frame, its registers and
    /// heap values, runs guest code only through nested calls, and continues or throws.
    pub const fn steps_in_lane(self) -> bool {
        matches!(
            self.generic_step(),
            Some(GenericStep::Lane | GenericStep::LaneResult)
        )
    }

    /// A lane step that is a call-out row (`Operation::call_out`) whose result the lane writes back to
    /// the frame (`Vm::call_out`).
    pub const fn steps_with_result(self) -> bool {
        matches!(self.generic_step(), Some(GenericStep::LaneResult))
    }

    /// A step that reads and writes only the variables of the activation that runs it (its locals,
    /// captures and names) and the registers it addresses, so a frameless activation makes it over
    /// its window (`Vm::owner_step`) as a frame does: the local, capture and name loads and stores.
    pub const fn steps_on_owner(self) -> bool {
        self.owned_step().is_some()
    }

    /// A call form that activates a script function: the plain call, the method, known, array, spread and
    /// forwarding calls, and the construction (the catalog's `Call` control flow).
    pub const fn makes_script_call(self) -> bool {
        matches!(self.control_flow_layout(), ControlFlowLayout::Call)
    }

    /// A load by name that throws for an unresolvable binding (every one but `typeof`'s).
    pub const fn is_throwing_name_load(self) -> bool {
        matches!(self.staged(), Some(Decoder::Proved))
    }

    /// `typeof`'s load by name: an unresolvable binding reads as `undefined` (ECMA-262 13.5.3.1 step 2).
    pub const fn loads_name_for_typeof(self) -> bool {
        self.loads_name() && !self.is_throwing_name_load()
    }

    /// An instruction that names a frame or environment local slot.
    pub(crate) const fn addresses_local_slot(self) -> bool {
        self.loads_frame_local() || self.addresses_env_local()
    }
}

impl ControlFlowLayout {
    /// Whether execution may continue at the next instruction.
    pub const fn falls_through(self) -> bool {
        !matches!(
            self,
            ControlFlowLayout::Jump | ControlFlowLayout::Terminal | ControlFlowLayout::BranchTable
        )
    }

    /// Whether the instruction may continue at its jump target.
    pub const fn jumps(self) -> bool {
        matches!(
            self,
            ControlFlowLayout::Jump | ControlFlowLayout::ConditionalJump
        )
    }

    /// Whether execution continues at the next instruction and nowhere else.
    pub(crate) const fn only_falls_through(self) -> bool {
        matches!(
            self,
            ControlFlowLayout::Fallthrough | ControlFlowLayout::Call
        )
    }
}

impl ImmediateLayout {
    /// Whether the immediate packs registers the op reads: a call window or a register pair.
    pub(crate) const fn packs_registers(self) -> bool {
        matches!(
            self,
            ImmediateLayout::CallWindow
                | ImmediateLayout::CallWindowWithEvalFlags
                | ImmediateLayout::SingleArgumentCallWindowWithEvalFlags
                | ImmediateLayout::RegisterPair
        )
    }
}

impl FieldLayout {
    /// Whether the field holds a tagged operand (a register, local, constant or field).
    pub(crate) const fn holds_operand(self) -> bool {
        matches!(
            self,
            FieldLayout::Operand | FieldLayout::NumericIndexOperand
        )
    }
}

#[cfg(test)]
mod role_tests {
    use super::super::{Op, Traits};

    /// The ops a predicate selects over the whole catalog.
    fn selected(predicate: impl Fn(Op) -> bool) -> Vec<Op> {
        (0..Op::COUNT)
            .filter_map(Op::from_index)
            .filter(|op| predicate(*op))
            .collect()
    }

    fn assert_selects(predicate: impl Fn(Op) -> bool, expected: &[Op]) {
        let found = selected(predicate);
        assert_eq!(
            found.len(),
            expected.len(),
            "selected {found:?}, expected {expected:?}"
        );
        assert!(
            expected.iter().all(|op| found.contains(op)),
            "selected {found:?}, expected {expected:?}"
        );
    }

    #[test]
    fn op_class_roles_select_the_ops_they_replaced() {
        assert_selects(Op::compares_and_jumps, &[Op::JumpBinaryFalse]);
        assert_selects(Op::copies_register, &[Op::Move]);
        assert_selects(Op::suspends, &[Op::Await, Op::Yield, Op::YieldStar]);
        assert_selects(
            Op::is_binary_arithmetic,
            &[Op::Binary, Op::NumericAdd, Op::NumericMultiply],
        );
        assert_selects(
            Op::is_indexed_access,
            &[
                Op::GetIndex,
                Op::SetIndex,
                Op::SetIndexStrict,
                Op::RequireObjectCoercible,
            ],
        );
        assert_selects(Op::stores_element, &[Op::SetIndex, Op::SetIndexStrict]);
        assert_selects(Op::stores_name, &[Op::StoreName]);
        assert_selects(
            Op::loads_name,
            &[Op::LoadName, Op::LoadNameCall, Op::LoadNameTypeof],
        );
        assert_selects(Op::is_throwing_name_load, &[Op::LoadName, Op::LoadNameCall]);
        assert_selects(Op::reads_arguments, &[Op::ArgumentsLength, Op::ArgumentGet]);
        assert_selects(Op::is_ordinary_call, &[Op::Call, Op::CallArray]);
        assert_selects(Op::captures_environment, &[Op::MakeClosure, Op::CloneEnv]);
        assert_selects(Op::is_truthiness_jump, &[Op::JumpFalse, Op::JumpTrue]);
        assert_selects(Op::addresses_capture, &[Op::LoadCapture, Op::StoreCapture]);
        assert_selects(
            Op::addresses_env_local,
            &[Op::LoadEnvLocal, Op::StoreEnvLocal],
        );
        assert_selects(Op::loads_frame_local, &[Op::LoadLocal, Op::LoadLocalPlain]);
        assert_selects(
            Op::is_relocatable_local_access,
            &[Op::LoadLocal, Op::StoreLocal],
        );
        assert_selects(|op| op.traits().has(Traits::PLAIN_CALL), &[Op::Call]);
    }
}
