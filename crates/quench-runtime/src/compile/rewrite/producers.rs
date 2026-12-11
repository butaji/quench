use super::*;

/// Whether `op`'s row makes one value into its result register and nothing else of its
/// registers: field A is the result, which it does not read; no other field writes a register
/// or names a window the result might fall in; it falls through or calls. Writing that value to
/// another register is then the same operation, which `ProducerMove` retargets to a `Move`'s
/// destination. A suspension (`Await`, `Yield`) writes its result on resume, from a frame the
/// tiers rebuild, so it keeps its register.
pub(in crate::compile) const fn plain_producer(op: Op) -> bool {
    const fn other_field_plain(layout: FieldLayout) -> bool {
        !matches!(
            layout,
            FieldLayout::ResultRegister
                | FieldLayout::WriteRegister
                | FieldLayout::ReadWriteRegister
                | FieldLayout::OptionalRegister
                | FieldLayout::RegisterWindowBase
                | FieldLayout::RegisterCount
        )
    }
    matches!(
        op.field_layout(InstructionField::A),
        FieldLayout::ResultRegister
    ) && other_field_plain(op.field_layout(InstructionField::B))
        && other_field_plain(op.field_layout(InstructionField::C))
        && !op.result_layout().reads_result_register()
        && op.control_flow_layout().only_falls_through()
        && !op.traits().has(Traits::REGISTER_COPY)
        && !op.traits().has(Traits::SUSPENDS)
}

/// Which ops are `plain_producer`s: the rows that make one value into their result (`ProducerMove`).
pub(super) const PLAIN_PRODUCERS: OpSet = row_ops!(op => plain_producer(op));

/// Whether `op`'s row makes a constant its result: the immediate is a constant-pool index, read
/// into the result register alone. `MakeConstArray` and `StringCaseIndex` also name an element
/// count, so they are not constant producers.
pub(super) const fn constant_producer(op: Op) -> bool {
    matches!(op.immediate_role(), ImmediateRole::ConstantIndex)
        && matches!(
            op.field_layout(InstructionField::A),
            FieldLayout::ResultRegister
        )
        && matches!(op.field_layout(InstructionField::B), FieldLayout::Unused)
        && matches!(op.field_layout(InstructionField::C), FieldLayout::Unused)
}

/// Which ops are `constant_producer`s (`ConstantLeft` and `ConstantRight`'s first op): `LoadConst`.
pub(super) const CONSTANT_PRODUCERS: OpSet = row_ops!(op => constant_producer(op));

/// Ops whose B and C fields are both `Operand` slots. A constant can fill either, and the
/// `ConstantLeft` handler rewrites C as well as B, so it needs both to be operand slots.
pub(super) const CONSTANT_LEFT_SITES: OpSet = row_ops!(op =>
    matches!(op.field_layout(InstructionField::B), FieldLayout::Operand)
        && matches!(op.field_layout(InstructionField::C), FieldLayout::Operand));

/// Ops whose C field is an `Operand` slot, which `ConstantRight` rewrites.
pub(super) const CONSTANT_RIGHT_SITES: OpSet =
    row_ops!(op => matches!(op.field_layout(InstructionField::C), FieldLayout::Operand));

/// Ops whose row reads a local into its result: a `ResultRegister` with a `NumericLocalTarget`
/// in B (`LoadLocal` and `LoadLocalPlain`). `LoadEnvLocal` reads an environment slot and has no
/// such B field.
pub(in crate::compile) const LOCAL_READERS: OpSet = row_ops!(op =>
    matches!(op.field_layout(InstructionField::A), FieldLayout::ResultRegister)
        && matches!(op.field_layout(InstructionField::B), FieldLayout::NumericLocalTarget));

/// Ops whose B field is a `FieldBase` looked up by a `FieldLookup` immediate: the base of a field
/// read (`GetField`). `LocalField`'s second op.
pub(super) const FIELD_LOOKUPS: OpSet = row_ops!(op =>
    matches!(op.field_layout(InstructionField::B), FieldLayout::FieldBase)
        && matches!(op.immediate_role(), ImmediateRole::FieldLookup));

/// Ops tagged `FRAME_LOCAL_STORE`: the first op of `StoreLoadLocal`.
pub(super) const FRAME_LOCAL_STORES: OpSet =
    row_ops!(op => op.traits().has(Traits::FRAME_LOCAL_STORE));

/// Ops tagged `FRAME_LOCAL_LOAD`: the second op of `StoreLoadLocal`.
pub(super) const FRAME_LOCAL_LOADS: OpSet =
    row_ops!(op => op.traits().has(Traits::FRAME_LOCAL_LOAD));

/// Ops tagged `BINARY_RESULT`: the first op of `BinaryJumpFalse`.
pub(super) const BINARY_RESULTS: OpSet = row_ops!(op => op.traits().has(Traits::BINARY_RESULT));

/// Ops tagged `JUMPS_ON_FALSE`: the second op of `BinaryJumpFalse`.
pub(super) const JUMPS_ON_FALSE: OpSet = row_ops!(op => op.traits().has(Traits::JUMPS_ON_FALSE));

/// Ops whose result may be written to `this` (`ResultLayout::allows_this_write`): the first op of `GetSetThis`.
pub(super) const THIS_WRITE_SOURCES: OpSet = row_ops!(op => op.result_layout().allows_this_write());

/// Ops tagged `THIS_FIELD_SINK`: the second op of `GetSetThis`.
pub(super) const THIS_FIELD_SINKS: OpSet = row_ops!(op => op.traits().has(Traits::THIS_FIELD_SINK));

/// Ops whose result may carry a numeric local target (`ResultLayout::allows_numeric_local`):
/// the arithmetic rows `Binary`, `NumericAdd`, `NumericMultiply`. Their store-compaction rules
/// use it as the first op.
pub(in crate::compile) const NUMERIC_LOCAL_PRODUCERS: OpSet =
    row_ops!(op => op.result_layout().allows_numeric_local());

/// Ops whose B and C are both `NumericIndexOperand` slots: the element read `GetIndex`, which
/// takes two local operands as indices.
pub(in crate::compile) const NUMERIC_INDEX_CONSUMERS: OpSet = row_ops!(op =>
    matches!(op.field_layout(InstructionField::B), FieldLayout::NumericIndexOperand)
        && matches!(op.field_layout(InstructionField::C), FieldLayout::NumericIndexOperand));
