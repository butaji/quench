//! The binding time of each operand and immediate: a location, a site, or a static constant,
//! which the instruction's division (Ershov's) reads. Kept as one block, since it re-derives
//! every field's binding time from the layout tables.

use super::*;

impl FieldLayout {
    /// An operand field is a location whose encoding may instead carry a
    /// constant; the constant is static, which the instruction decides.
    pub(crate) const fn binding_time(self) -> BindingTime {
        match self {
            Self::ResultRegister
            | Self::Register
            | Self::WriteRegister
            | Self::ReadWriteRegister
            | Self::OptionalRegister
            | Self::OptionalReadRegister
            | Self::NumericLocalTarget
            | Self::RegisterWindowBase
            | Self::ConstructArguments
            | Self::FieldBase
            | Self::Operand
            | Self::NumericIndexOperand => BindingTime::Location,
            Self::CacheSiteIndex | Self::FieldLookupCacheSiteIndex => BindingTime::Site,
            Self::Unused
            | Self::NumericLocalStoreMarker
            | Self::FunctionIndex
            | Self::ElementCount
            | Self::RegisterCount
            | Self::WideIndexChunk
            | Self::BooleanFlag
            | Self::BinaryOperator
            | Self::SignedConstant
            | Self::WasmPayloadType
            | Self::StaticOffset => BindingTime::Static,
        }
    }
}

impl ImmediateRole {
    /// An index into a side table whose entry names the registers its op reads (a method site, a
    /// superinstruction), so the instruction alone fixes none of them.
    pub const fn indexes_reads(self) -> bool {
        matches!(self, Self::MethodSiteIndex | Self::SuperinstructionIndex)
    }

    /// A layout-encoded immediate packs register windows or capture slots
    /// unless it is a plain scalar.
    pub(crate) const fn binding_time(self, layout: ImmediateLayout) -> BindingTime {
        match self {
            Self::LayoutEncoded => layout_encoded_binding_time(layout),
            Self::LocalSlot | Self::WasmInstanceSlot => BindingTime::Location,
            Self::TemplateSiteIndex
            | Self::RegExpLiteralSiteIndex
            | Self::MethodSiteIndex
            | Self::ObjectSiteIndex
            | Self::FieldLookup => BindingTime::Site,
            // Every other immediate is static.
            _ => BindingTime::Static,
        }
    }
}

/// A layout-encoded immediate's binding time: a plain scalar is static, while the packed
/// register windows and capture slots it may carry are locations.
const fn layout_encoded_binding_time(layout: ImmediateLayout) -> BindingTime {
    match layout {
        ImmediateLayout::Scalar => BindingTime::Static,
        ImmediateLayout::CaptureDepthAndSlot
        | ImmediateLayout::CallWindow
        | ImmediateLayout::CallWindowWithEvalFlags
        | ImmediateLayout::SingleArgumentCallWindowWithEvalFlags
        | ImmediateLayout::ConstructCountAndFlags
        | ImmediateLayout::RegisterPair => BindingTime::Location,
    }
}

impl Op {
    /// The binding time of each input, in field order `a`, `b`, `c`, then the
    /// immediate: Ershov's division of this instruction.
    pub(crate) const fn input_binding_times(self) -> [BindingTime; 4] {
        [
            self.field_layout(InstructionField::A).binding_time(),
            self.field_layout(InstructionField::B).binding_time(),
            self.field_layout(InstructionField::C).binding_time(),
            self.immediate_role().binding_time(self.immediate_layout()),
        ]
    }
}
