//! Operand and immediate layouts, instruction roles, and the opcode accessors built on them.

use super::*;

impl FieldLayout {
    pub const fn is_register_field(self) -> bool {
        matches!(
            self,
            Self::ResultRegister
                | Self::Register
                | Self::RegisterWindowBase
                | Self::LoopWindowBase
                | Self::WriteRegister
                | Self::ReadWriteRegister
        )
    }

    #[inline]
    pub const fn reads_register(self) -> bool {
        matches!(
            self,
            Self::Register
                | Self::RegisterWindowBase
                | Self::LoopWindowBase
                | Self::ReadWriteRegister
        )
    }

    #[inline]
    pub(crate) const fn writes_register(self) -> bool {
        matches!(self, Self::WriteRegister | Self::ReadWriteRegister)
    }

    #[inline]
    pub(crate) const fn is_operand_field(self) -> bool {
        matches!(self, Self::Operand | Self::NumericIndexOperand)
    }
}

impl Op {
    #[inline]
    pub(crate) const fn has_result_register(self) -> bool {
        matches!(
            self.field_layout(InstructionField::A),
            FieldLayout::ResultRegister
        )
    }

    /// Whether the call immediate carries direct-eval flags, which make the call site reach
    /// bindings by name when its callee is the realm's `eval`.
    #[inline]
    pub(crate) const fn is_call_with_eval_flags(self) -> bool {
        matches!(
            self.immediate_layout(),
            ImmediateLayout::CallWindowWithEvalFlags
                | ImmediateLayout::SingleArgumentCallWindowWithEvalFlags
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstructionField {
    A,
    B,
    C,
}

impl InstructionField {
    pub const ALL: &'static [Self; 3] = &[Self::A, Self::B, Self::C];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImmediateRole {
    LayoutEncoded,
    Unused,
    ConstantIndex,
    EnvironmentCloneIndex,
    ClosureFunctionIndex,
    ArrayLength,
    /// The lowest case value of a dense int switch (`IntCaseIndex`), an `i32` as its bits.
    IntCaseMinimum,
    AtomIndex,
    LocalSlot,
    GlobalLexicalIndex,
    FunctionNamePrefix,
    PropertyDefinitionMode,
    BooleanFlag,
    ArrayIndex,
    BinaryOperator,
    AdditionOperator,
    MultiplicationOperator,
    UnaryOperator,
    WasmSignatureIndex,
    WasmFunctionIndex,
    WasmSimdOperator,
    WasmMemoryLoadOperator,
    WasmMemoryStoreOperator,
    WasmMemoryOffset,
    WasmInstanceSlot,
    WasmAtomicOperator,
    WasmI32Immediate,
    WasmI32UnaryOperator,
    WasmI31Operator,
    WasmExternalConversion,
    WasmReferenceTarget,
    WasmNonNullCheck,
    WasmGcTypeIndex,
    WasmGcField,
    WasmExceptionFieldIndex,
    WasmI64BinaryOperator,
    WasmI64UnaryOperator,
    WasmScalarConversionOperator,
    WasmF32BinaryOperator,
    WasmF32UnaryOperator,
    WasmF64BinaryOperator,
    WasmF64UnaryOperator,
    TemplateSiteIndex,
    RegExpLiteralSiteIndex,
    LiteralTemplateIndex,
    JumpTarget,
    BranchTableCases,
    MethodSiteIndex,
    ObjectSiteIndex,
    SuperinstructionIndex,
    FieldLookup,
    WideInstructionIndex,
}

macro_rules! property_definition_modes {
    ($($mode:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u32)]
        pub enum PropertyDefinitionMode { $($mode),+ }

        impl PropertyDefinitionMode {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$mode),+];

            #[inline]
            pub fn from_word(word: u32) -> Option<Self> {
                Self::ALL.get(usize::try_from(word).ok()?).copied()
            }

            #[inline]
            pub(crate) const fn word(self) -> u32 {
                self as u32
            }
        }
    };
}

property_definition_modes!(
    Method,
    ReadonlyMethod,
    Getter,
    Setter,
    EnumerableGetter,
    EnumerableSetter,
);

impl Op {
    /// Whether an instruction of this op with field `b` names an atom by its immediate: an
    /// atom index, or a field lookup by name (`FieldLookup::Atom`; through a nested field
    /// site it names the site).
    #[inline]
    pub(crate) fn immediate_names_atom(self, b: u16) -> bool {
        match self.immediate_role() {
            ImmediateRole::AtomIndex => true,
            ImmediateRole::FieldLookup => b != FieldBase::NESTED,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NumericLocalStoreTarget {
    pub(crate) register: Register,
    pub(crate) decrement: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OperandLayout {
    pub(super) a: FieldLayout,
    pub(super) b: FieldLayout,
    pub(super) c: FieldLayout,
}

impl OperandLayout {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) const fn field(self, field: InstructionField) -> FieldLayout {
        match field {
            InstructionField::A => self.a,
            InstructionField::B => self.b,
            InstructionField::C => self.c,
        }
    }
}

/// What to do after a row produces its result. The numeric local destination
/// shares an encoding bit with a receiver write, but is a separate store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowCompletion {
    Continue,
    Return,
    SetThis,
    SetThisAndReturn,
}

impl ResultLayout {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn completion(self, flags: u16) -> Option<RowCompletion> {
        if flags & !self.allowed_flags() != 0 {
            return None;
        }
        let receiver = self.allows_this_write() && flags & SET_THIS_REGISTER != 0;
        Some(match (receiver, flags & RETURN_REGISTER != 0) {
            (false, false) => RowCompletion::Continue,
            (false, true) => RowCompletion::Return,
            (true, false) => RowCompletion::SetThis,
            (true, true) => RowCompletion::SetThisAndReturn,
        })
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub const fn allowed_flags(self) -> u16 {
        match self {
            Self::Register => NO_RESULT_FLAGS,
            Self::RegisterReadWrite => NO_RESULT_FLAGS,
            Self::Returnable => RETURN_REGISTER,
            Self::ReturnableAndThis => RETURN_REGISTER | SET_THIS_REGISTER,
            Self::NumericReturnable => RETURN_REGISTER | NUMERIC_LOCAL_TARGET,
        }
    }

    #[inline]
    pub(crate) const fn allows_return(self) -> bool {
        matches!(
            self,
            Self::Returnable | Self::ReturnableAndThis | Self::NumericReturnable
        )
    }

    #[inline]
    pub(crate) const fn allows_this_write(self) -> bool {
        matches!(self, Self::ReturnableAndThis)
    }

    #[inline]
    pub(crate) const fn reads_result_register(self) -> bool {
        matches!(self, Self::RegisterReadWrite)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn allows_numeric_local(self) -> bool {
        matches!(self, Self::NumericReturnable)
    }
}

impl ImmediateLayout {
    pub(super) const DIRECT_EVAL_FLAG_BIT: u32 = u32::BITS - 1;
    pub(super) const PARAMETER_EVAL_FLAG_BIT: u32 = Self::DIRECT_EVAL_FLAG_BIT - 1;
    pub(super) const CALL_BASE_SHIFT: u32 = u16::BITS;
    pub(super) const CALL_BASE_WIDTH: u32 = Self::PARAMETER_EVAL_FLAG_BIT - Self::CALL_BASE_SHIFT;
    pub(super) const CALL_BASE_MASK: u32 =
        ((1 << Self::CALL_BASE_WIDTH) - 1) << Self::CALL_BASE_SHIFT;
    pub(super) const ARGUMENT_COUNT_MASK: u32 = u16::MAX as u32;
    pub(super) const DIRECT_EVAL_FLAG: u32 = 1 << Self::DIRECT_EVAL_FLAG_BIT;
    pub(super) const PARAMETER_EVAL_FLAG: u32 = 1 << Self::PARAMETER_EVAL_FLAG_BIT;
    pub(super) const SUPER_CONSTRUCT_FLAG: u32 = Self::DIRECT_EVAL_FLAG;
    pub(super) const CONSTRUCT_ARRAY_FLAG: u32 = Self::PARAMETER_EVAL_FLAG;
    pub(super) const PAIR_SECOND_SHIFT: u32 = u16::BITS;
    pub(super) const PAIR_FIELD_MASK: u32 = u16::MAX as u32;

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) const fn uses_packed_pair(self) -> bool {
        matches!(
            self,
            Self::CaptureDepthAndSlot
                | Self::CallWindow
                | Self::CallWindowWithEvalFlags
                | Self::SingleArgumentCallWindowWithEvalFlags
        )
    }

    pub const fn call_immediate(
        base: Register,
        count: u16,
        direct_eval: bool,
        parameter_eval: bool,
    ) -> u32 {
        ((base.raw() as u32) << Self::CALL_BASE_SHIFT)
            | (count as u32)
            | (if direct_eval {
                Self::DIRECT_EVAL_FLAG
            } else {
                0
            })
            | (if parameter_eval {
                Self::PARAMETER_EVAL_FLAG
            } else {
                0
            })
    }

    /// A lane `Call` record whose result register is dead after the call (`derive_lane_view`).
    /// Lane call records carry no eval flags (`call_fits_in_lane`), so the flag reuses the
    /// direct-eval bit; a callee whose result is unobservable may skip building it.
    pub const LANE_CALL_RESULT_UNUSED_FLAG: u32 = Self::DIRECT_EVAL_FLAG;

    #[inline]
    pub const fn call_result_used_in_lane(imm: u32) -> bool {
        imm & Self::LANE_CALL_RESULT_UNUSED_FLAG == 0
    }

    /// A lane `Call` record whose result only the `Await` right after it reads
    /// (`derive_lane_view`). Lane call records carry no eval flags, so the flag reuses the
    /// parameter-eval bit; a settling callee there needs no promise for a primitive result.
    pub const LANE_CALL_RESULT_AWAITED_FLAG: u32 = Self::PARAMETER_EVAL_FLAG;

    #[inline]
    pub const fn call_result_awaited_in_lane(imm: u32) -> bool {
        imm & Self::LANE_CALL_RESULT_AWAITED_FLAG != 0
    }

    #[inline]
    pub const fn direct_eval(imm: u32) -> bool {
        imm & Self::DIRECT_EVAL_FLAG != 0
    }

    #[inline]
    pub const fn parameter_eval(imm: u32) -> bool {
        imm & Self::PARAMETER_EVAL_FLAG != 0
    }

    #[inline]
    pub const fn call_window_base(imm: u32) -> Register {
        Register::from_raw(((imm & Self::CALL_BASE_MASK) >> Self::CALL_BASE_SHIFT) as u16)
    }

    #[inline]
    pub const fn argument_count(imm: u32) -> u16 {
        (imm & Self::ARGUMENT_COUNT_MASK) as u16
    }

    #[inline]
    pub const fn capture_depth(imm: u32) -> u16 {
        (imm >> Self::PAIR_SECOND_SHIFT) as u16
    }

    #[inline]
    pub const fn capture_slot(imm: u32) -> u16 {
        (imm & Self::PAIR_FIELD_MASK) as u16
    }

    #[inline]
    pub const fn capture_immediate(depth: usize, slot: u16) -> u32 {
        ((depth as u32) << Self::PAIR_SECOND_SHIFT) | slot as u32
    }

    #[inline]
    pub const fn register_pair(imm: u32) -> (Register, Register) {
        (
            Register::from_raw((imm & Self::PAIR_FIELD_MASK) as u16),
            Register::from_raw((imm >> Self::PAIR_SECOND_SHIFT) as u16),
        )
    }

    #[inline]
    pub(crate) const fn register_pair_immediate(first: Register, second: Register) -> u32 {
        ((second.raw() as u32) << Self::PAIR_SECOND_SHIFT) | first.raw() as u32
    }

    pub(crate) const fn construct_immediate(
        count: u16,
        super_call: bool,
        array_arguments: bool,
    ) -> u32 {
        (count as u32)
            | (if super_call {
                Self::SUPER_CONSTRUCT_FLAG
            } else {
                0
            })
            | (if array_arguments {
                Self::CONSTRUCT_ARRAY_FLAG
            } else {
                0
            })
    }

    #[inline]
    pub const fn super_construct(imm: u32) -> bool {
        imm & Self::SUPER_CONSTRUCT_FLAG != 0
    }

    #[inline]
    pub const fn construct_array_arguments(imm: u32) -> bool {
        imm & Self::CONSTRUCT_ARRAY_FLAG != 0
    }
}

#[cfg(test)]
mod completion_tests {
    use super::*;

    #[test]
    fn only_receiver_layouts_turn_the_shared_bit_into_a_store() {
        use RowCompletion::*;
        let plain = [Some(Continue), None, None, None];
        for (layout, expected) in [
            (ResultLayout::Register, plain),
            (ResultLayout::RegisterReadWrite, plain),
            (ResultLayout::Returnable, [Some(Continue), Some(Return), None, None]),
            (ResultLayout::NumericReturnable, [Some(Continue), Some(Return), Some(Continue), Some(Return)]),
            (ResultLayout::ReturnableAndThis, [Some(Continue), Some(Return), Some(SetThis), Some(SetThisAndReturn)]),
        ] {
            let masks = [0, RETURN_REGISTER, SET_THIS_REGISTER, RETURN_REGISTER | SET_THIS_REGISTER];
            assert_eq!(masks.map(|mask| layout.completion(mask)), expected);
            assert_eq!(layout.completion(1), None);
        }
    }
}
