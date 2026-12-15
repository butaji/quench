//! Element access as staged rows: `base[key]` (`GetIndex`) and `base[key] = value`
//! (`SetIndex`) over a dense array's backing. The array is proved once per access (`dense_view`:
//! a direct array record, its backing and, for a store, its sole ownership; a frame that kept
//! the proof answers it), the key's int32 is read through the frame, and the element is the
//! shared dense read or replacement (`elements`). A frame that kept the view of a typed array
//! (`ElementView::Typed`, proved once at its loop's entering edge) answers the same rows with the
//! typed element (`typed_elements`): a Number read, a Number store converted to the kind. What the dense arm cannot decide (a hole, an
//! index past the backing, a store that adds an element or needs the barrier's log, a key that
//! is no int32) is the frame's host path (`PropertyFrame::index_get_host`, `store_added`):
//! the VM's own element step, which the interpreter makes itself.
//!
//! The interpreter's reads and replacements of a record array are the same rows without a
//! frame (`elements::concrete_record_element`, `concrete_record_replace`).

use super::elements::{DenseView, prove_view, read_element, replace_present};
use super::property::Owner;
use super::typed_elements::{
    TypedView, typed_read, typed_read_value, typed_write, typed_write_int,
};
use super::{Concrete, ElementFrame, NumericStage, Operation, Stage, Step};
#[cfg(not(stencil_build))]
use crate::bytecode::{Op, WideInstruction};
use crate::staged::CallKind;
use crate::bytecode::{Operand, Register};
use crate::typed_ir::Type;

#[path = "element_rows/host_steps.rs"]
mod host_steps;
use host_steps::read_host;
#[path = "element_rows/write_steps.rs"]
mod write_steps;
use write_steps::write;

/// An array's elements as an access reads them, once proved: a dense array's backing or a
/// typed array's elements, whose kind the proof carries.
#[derive(Clone, Copy)]
pub enum ElementView<W> {
    Dense(DenseView<W>),
    Typed(TypedView<W>),
}

#[cfg(not(stencil_build))]
impl<W, P> Operation<W, P> {
    #[cfg(not(stencil_build))]
    /// The element rows of `decode`: `GetIndex` of a register base and a register or immediate
    /// key (the tier defines the result register), and `SetIndex`; `None` where the instruction
    /// completes a frame or an operand names a local or a field.
    #[inline(always)]
    pub fn decode_element(instruction: WideInstruction) -> Option<Self> {
        if instruction.result_flags() != 0 {
            return None;
        }
        Some(match instruction.op() {
            Op::GetIndex => match instruction.operand_b().register_index() {
                Some(base) => Self::ElementRead {
                    base,
                    key: instruction.operand_c(),
                    destination: instruction.result_register(),
                },
                None => Self::ElementReadOperand {
                    destination: instruction.result_register(),
                    base: instruction.operand_b(),
                    key: instruction.operand_c(),
                },
            },
            Op::SetIndex => Self::ElementWrite {
                value: instruction.register_a(),
                base: instruction.register_b(),
                key: instruction.register_c(),
                strict: instruction.boolean_flag().unwrap_or(false),
            },
            Op::Nop { .. } | Op::CloneEnv { .. } | Op::Wide { .. } | Op::LoadConst { .. } |
            Op::LoadLocal { .. } | Op::StoreLocal { .. } | Op::StoreVarBinding { .. } |
            Op::LoadEnvLocal { .. } | Op::StoreEnvLocal { .. } | Op::LoadCapture { .. } |
            Op::StoreCapture { .. } | Op::LoadName { .. } | Op::LoadNameCall { .. } |
            Op::LoadNameTypeof { .. } | Op::ResolveName { .. } | Op::LoadResolvedName { .. } |
            Op::DeleteName { .. } | Op::StoreName { .. } | Op::LoadGlobalLexical { .. } |
            Op::StoreGlobalLexical { .. } | Op::StoreResolvedName { .. } | Op::LoadThis { .. } |
            Op::LoadCallee { .. } | Op::LoadImportMeta { .. } | Op::MakeClosure { .. } |
            Op::MakeArray { .. } | Op::MakeConstArray { .. } | Op::StringCaseIndex { .. } |
            Op::IntCaseIndex { .. } | Op::MakeLiteralTemplate { .. } | Op::MakeObject { .. } |
            Op::MakeObject2 { .. } | Op::MakeObjectLiteral { .. } |
            Op::SuperConstArrayObject2 { .. } | Op::GetIterator { .. } |
            Op::GetAsyncIterator { .. } | Op::CreateRegExpLiteral { .. } |
            Op::IteratorClose { .. } | Op::AppendArray { .. } |
            Op::RequireObjectCoercible { .. } | Op::RequireIteratorResult { .. } |
            Op::SuperCallCheck { .. } | Op::IteratorCleanupPush { .. } |
            Op::IteratorCleanupPop { .. } | Op::ForInNext { .. } | Op::ForInStart { .. } |
            Op::GetEnumerated { .. } | Op::SetFunctionName { .. } |
            Op::SetFunctionNameKey { .. } | Op::InitializeTdz { .. } | Op::Await { .. } |
            Op::Yield { .. } | Op::YieldStar { .. } | Op::GetField { .. } |
            Op::ToPropertyKey { .. } | Op::ToNumeric { .. } | Op::CopyDataProperties { .. } |
            Op::MarkPrivateName { .. } | Op::DefinePrivateField { .. } | Op::SetField { .. } |
            Op::DefineComputedField { .. } | Op::SetThisField { .. } |
            Op::DefineArrayElement { .. } | Op::Binary { .. } | Op::IncDec { .. } |
            Op::Unary { .. } | Op::StringConcat { .. } | Op::Delete { .. } |
            Op::CheckPrivate { .. } | Op::PrivateIn { .. } | Op::Move { .. } | Op::Call { .. } |
            Op::CallArray { .. } | Op::CallSpread { .. } | Op::CallKnown { .. } |
            Op::CallMethod { .. } | Op::CallThisMethod { .. } | Op::Construct { .. } |
            Op::Jump { .. } | Op::JumpFalse { .. } | Op::JumpBinaryFalse { .. } |
            Op::Return { .. } | Op::Throw { .. } | Op::NumericAdd { .. } |
            Op::NumericMultiply { .. } | Op::InitializeThis { .. } |
            Op::CacheTemplateObject { .. } | Op::LoadCachedTemplateObject { .. } |
            Op::DefineField { .. } | Op::ValidateClassHeritage { .. } |
            Op::SetFieldStrict { .. } | Op::SetThisFieldStrict { .. } |
            Op::LoadLocalPlain { .. } | Op::StoreLocalPlain { .. } | Op::JumpTrue { .. } |
            Op::CallForwardingArguments { .. } | Op::WasmI32Add { .. } |
            Op::WasmI32Subtract { .. } | Op::WasmI32Multiply { .. } |
            Op::WasmI32DivideSigned { .. } | Op::WasmI32DivideUnsigned { .. } |
            Op::WasmI32RemainderSigned { .. } | Op::WasmI32RemainderUnsigned { .. } |
            Op::WasmI32And { .. } | Op::WasmI32Or { .. } | Op::WasmI32Xor { .. } |
            Op::WasmI32ShiftLeft { .. } | Op::WasmI32ShiftRightSigned { .. } |
            Op::WasmI32ShiftRightUnsigned { .. } | Op::WasmI32RotateLeft { .. } |
            Op::WasmI32RotateRight { .. } | Op::WasmI32Equal { .. } | Op::WasmI32NotEqual { .. } |
            Op::WasmI32LessSigned { .. } | Op::WasmI32LessUnsigned { .. } |
            Op::WasmI32GreaterSigned { .. } | Op::WasmI32GreaterUnsigned { .. } |
            Op::WasmI32LessEqualSigned { .. } | Op::WasmI32LessEqualUnsigned { .. } |
            Op::WasmI32GreaterEqualSigned { .. } | Op::WasmI32GreaterEqualUnsigned { .. } |
            Op::WasmI32AddImmediate { .. } | Op::WasmI32SubtractImmediate { .. } |
            Op::WasmI32MultiplyImmediate { .. } | Op::WasmI32DivideSignedImmediate { .. } |
            Op::WasmI32DivideUnsignedImmediate { .. } |
            Op::WasmI32RemainderSignedImmediate { .. } |
            Op::WasmI32RemainderUnsignedImmediate { .. } | Op::WasmI32AndImmediate { .. } |
            Op::WasmI32OrImmediate { .. } | Op::WasmI32XorImmediate { .. } |
            Op::WasmI32ShiftLeftImmediate { .. } | Op::WasmI32ShiftRightSignedImmediate { .. } |
            Op::WasmI32ShiftRightUnsignedImmediate { .. } |
            Op::WasmI32RotateLeftImmediate { .. } | Op::WasmI32RotateRightImmediate { .. } |
            Op::WasmI32EqualImmediate { .. } | Op::WasmI32NotEqualImmediate { .. } |
            Op::WasmI32LessSignedImmediate { .. } | Op::WasmI32LessUnsignedImmediate { .. } |
            Op::WasmI32GreaterSignedImmediate { .. } |
            Op::WasmI32GreaterUnsignedImmediate { .. } |
            Op::WasmI32LessEqualSignedImmediate { .. } |
            Op::WasmI32LessEqualUnsignedImmediate { .. } |
            Op::WasmI32GreaterEqualSignedImmediate { .. } |
            Op::WasmI32GreaterEqualUnsignedImmediate { .. } |
            Op::WasmI32ShiftRightUnsignedAndImmediate { .. } |
            Op::WasmI32AddImmediateJumpNonZero { .. } | Op::WasmInstanceBinding { .. } |
            Op::WasmFillRegisters { .. } | Op::WasmSelect { .. } | Op::WasmJumpI32Zero { .. } |
            Op::WasmJumpI32NonZero { .. } | Op::WasmBranchTable { .. } |
            Op::WasmJumpI32Equal { .. } | Op::WasmJumpI32NotEqual { .. } |
            Op::WasmJumpI32LessSigned { .. } | Op::WasmJumpI32LessUnsigned { .. } |
            Op::WasmJumpI32GreaterSigned { .. } | Op::WasmJumpI32GreaterUnsigned { .. } |
            Op::WasmJumpI32LessEqualSigned { .. } | Op::WasmJumpI32LessEqualUnsigned { .. } |
            Op::WasmJumpI32GreaterEqualSigned { .. } |
            Op::WasmJumpI32GreaterEqualUnsigned { .. } | Op::WasmJumpI32EqualImmediate { .. } |
            Op::WasmJumpI32NotEqualImmediate { .. } | Op::WasmJumpI32LessSignedImmediate { .. } |
            Op::WasmJumpI32LessUnsignedImmediate { .. } |
            Op::WasmJumpI32GreaterSignedImmediate { .. } |
            Op::WasmJumpI32GreaterUnsignedImmediate { .. } |
            Op::WasmJumpI32LessEqualSignedImmediate { .. } |
            Op::WasmJumpI32LessEqualUnsignedImmediate { .. } |
            Op::WasmJumpI32GreaterEqualSignedImmediate { .. } |
            Op::WasmJumpI32GreaterEqualUnsignedImmediate { .. } | Op::WasmI32Unary { .. } |
            Op::WasmI64Binary { .. } | Op::WasmI64BinaryImmediate { .. } |
            Op::WasmI64Unary { .. } | Op::WasmI64BinaryRaw { .. } |
            Op::WasmI64BinaryImmediateRaw { .. } | Op::WasmI64UnaryRaw { .. } |
            Op::WasmF64BinaryRaw { .. } | Op::WasmF64UnaryRaw { .. } | Op::WasmReturn64 { .. } |
            Op::WasmScalarConvert { .. } | Op::WasmF32Binary { .. } | Op::WasmF32Unary { .. } |
            Op::WasmF64Binary { .. } | Op::WasmF64Unary { .. } | Op::WasmTableInit { .. } |
            Op::WasmIndirectTarget { .. } | Op::WasmGlobalGet { .. } | Op::WasmGlobalSet { .. } |
            Op::WasmRefFunc { .. } | Op::WasmRefIsNull { .. } | Op::WasmTableSize { .. } |
            Op::WasmTableGet { .. } | Op::WasmTableSet { .. } | Op::WasmTableGrow { .. } |
            Op::WasmTableFill { .. } | Op::WasmTableCopy { .. } | Op::WasmMemoryInit { .. } |
            Op::WasmMemoryCopy { .. } | Op::WasmMemoryFill { .. } | Op::WasmMemoryAddress { .. } |
            Op::WasmMemoryLoad { .. } | Op::WasmMemoryStore { .. } | Op::WasmI32Load { .. } |
            Op::WasmI64Load { .. } | Op::WasmF32Load { .. } | Op::WasmF64Load { .. } |
            Op::WasmI32Load8S { .. } | Op::WasmI32Load8U { .. } | Op::WasmI32Load16S { .. } |
            Op::WasmI32Load16U { .. } | Op::WasmI64Load8S { .. } | Op::WasmI64Load8U { .. } |
            Op::WasmI64Load16S { .. } | Op::WasmI64Load16U { .. } | Op::WasmI64Load32S { .. } |
            Op::WasmI64Load32U { .. } | Op::WasmI32Store { .. } | Op::WasmI64Store { .. } |
            Op::WasmF32Store { .. } | Op::WasmF64Store { .. } | Op::WasmI32Store8 { .. } |
            Op::WasmI32Store16 { .. } | Op::WasmI64Store8 { .. } | Op::WasmI64Store16 { .. } |
            Op::WasmI64Store32 { .. } | Op::WasmMemorySize { .. } | Op::WasmMemoryGrow { .. } |
            Op::WasmUnreachable { .. } | Op::WasmSimd { .. } | Op::WasmSimdShuffle { .. } |
            Op::DefinePropertyRecord { .. } | Op::WasmRefAsNonNull { .. } | Op::WasmI31 { .. } |
            Op::WasmRefTest { .. } | Op::WasmRefCast { .. } | Op::WasmRefEq { .. } |
            Op::WasmStructNew { .. } | Op::WasmStructNewDefault { .. } |
            Op::WasmStructGet { .. } | Op::WasmStructGetS { .. } | Op::WasmStructGetU { .. } |
            Op::WasmStructSet { .. } | Op::WasmStructGetRaw { .. } | Op::WasmStructSetRaw { .. } |
            Op::WasmArrayNew { .. } | Op::WasmArrayNewDefault { .. } |
            Op::WasmArrayNewFixed { .. } | Op::WasmArrayLen { .. } | Op::WasmArrayGet { .. } |
            Op::WasmArrayGetS { .. } | Op::WasmArrayGetU { .. } | Op::WasmArraySet { .. } |
            Op::WasmArrayGetRaw { .. } | Op::WasmArraySetRaw { .. } |
            Op::WasmExternalConversion { .. } | Op::WasmArrayFill { .. } |
            Op::WasmArrayCopy { .. } | Op::WasmArrayNewData { .. } | Op::WasmArrayNewElem { .. } |
            Op::WasmArrayInitData { .. } | Op::WasmArrayInitElem { .. } |
            Op::WasmExceptionNew { .. } | Op::WasmExceptionMatch { .. } |
            Op::WasmExceptionPayload { .. } | Op::WasmThrowRef { .. } |
            Op::WasmStructNewDesc { .. } | Op::WasmStructNewDefaultDesc { .. } |
            Op::WasmRefGetDesc { .. } | Op::WasmDescriptorTest { .. } |
            Op::WasmDescriptorCast { .. } | Op::WasmAtomicAccess { .. } |
            Op::WasmAtomicFence { .. } | Op::SetFunctionDebugName { .. } |
            Op::ArgumentsLength { .. } | Op::ArgumentGet { .. } | Op::RestLength { .. } |
            Op::RestGet { .. } | Op::CallRest { .. } | Op::CallFirstChunk { .. } |
            Op::ConstantFieldsHeld { .. } | Op::WasmSegmentDrop { .. } | Op::TierPrologue { .. } |
            Op::BodyEntry { .. } => return None,
        })
    }
}

/// The dense view of `base` this access proves and keeps, from the array records.
#[inline(always)]
fn prove_and_keep<S: Stage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: S::Word,
    writable: bool,
    miss: S::Miss,
) -> Option<DenseView<S::Word>> {
    stage.heap_read();
    let records = frame.array_records(stage)?;
    let objects = frame.indexed_object_records(stage);
    let view = prove_view(stage, records, objects, base, writable, miss)?;
    frame.keep_view(stage, base, writable, view);
    Some(view)
}

/// The dense view of `base` the frame kept of an earlier access, else the one this access proves
/// and keeps.
#[inline(always)]
fn dense_view<S: Stage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: S::Word,
    writable: bool,
    miss: S::Miss,
) -> Option<DenseView<S::Word>> {
    if let Some(ElementView::Dense(view)) = frame.kept_view(stage, base, writable) {
        return Some(view);
    }
    prove_and_keep(stage, frame, base, writable, miss)
}

/// The distance from the tagged key to the int32 tag is the index. After subtracting
/// origin (0 or 1), a negative int32 still lands at or beyond i32::MAX. Every other
/// tag lands farther away. The span's unsigned bounds check therefore proves all
/// three facts together, provided the distance stays full width until that check.
#[inline(always)]
pub(super) fn span_access<S: Stage>(
    stage: &mut S,
    view: DenseView<S::Word>,
    key: S::Word,
) -> (DenseView<S::Word>, S::Word) {
    let index = super::value::int_payload(stage, key);
    (DenseView { within: false, ..view }, index)
}

/// `base[key]` of a frame that keeps no views: the element of any backing in place, else the
/// host read.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn read_any_backing<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    object: S::Word,
    key: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
    stage.heap_read();
    let records = frame.array_records(stage)?;
    let objects = frame.indexed_object_records(stage);
    let Some(index) = frame.index_offset(stage, key, miss) else {
        return read_host(stage, frame, object, key, miss);
    };
    stage.heap_read();
    frame.element_probed(
        stage,
        miss,
        #[inline(always)]
        |stage, _, absent| {
            super::elements::any_backing_element(stage, records, objects, object, index, absent)
        },
        #[inline(always)]
        |stage, frame, miss| read_host(stage, frame, object, key, miss),
    )
}

/// `base[key]` through the view the access proved: a typed array's element, or the present dense
/// element, else the host read. The key's int32 is proved first, and leaves at the frame's miss
/// edge where it does not hold.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn read_view<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    view: ElementView<S::Word>,
    object: S::Word,
    key: Operand,
    miss: S::Miss,
) -> Option<S::Word> {
    let index = frame.index_key(stage, key, miss)?;
    let index = stage.uextend32(index);
    match view {
        ElementView::Typed(view) if frame.typed_values() => {
            typed_read_value(stage, view, index, miss)
        }
        // An integer element that fits int32 is the int itself (`typed_read_integer`: the load,
        // with no Number made of it), so a consumer that wants an int -- a `switch`'s
        // `IntCaseIndex`, which otherwise converts a double on every dispatch -- reads it as one.
        ElementView::Typed(view) => typed_read(stage, view, index, miss),
        ElementView::Dense(view) => {
            stage.heap_read();
            frame.element_probed(
                stage,
                miss,
                #[inline(always)]
                |stage, _, absent| read_element(stage, view, index, absent),
                #[inline(always)]
                |stage, frame, miss| read_host(stage, frame, object, key, miss),
            )
        }
    }
}

/// The field lookup of `atom` on `base` that an access at a key the frame proves named is (`ElementFrame::named_key`):
/// the named access the key rule reduces it to, at no cache site of its own.
#[cfg(not(stencil_build))]
#[inline]
fn named_lookup(base: crate::bytecode::FieldBase, atom: u32) -> crate::bytecode::FieldLookup {
    crate::bytecode::FieldLookup::Atom {
        atom,
        base,
        cache_site: crate::bytecode::SHARED_UNCACHED_SITE,
    }
}

/// `base[key]`: the present dense element, else the VM's read; a typed array's element where the
/// frame kept the view of one. The array and the key's int32 are proved first, and leave at the
/// frame's miss edge where they do not hold, so the host read only ever follows a hole or an
/// index past the backing.
#[inline(always)]
fn read<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Register,
    key: Operand,
) -> Option<S::Word> {
    #[cfg(not(stencil_build))]
    if let Some(atom) = frame.named_key(key) {
        let miss = frame.miss();
        let base = crate::bytecode::FieldBase::register(base);
        return super::property::get_field(stage, frame, base, named_lookup(base, atom), miss);
    }
    #[cfg(not(stencil_build))]
    if let Some(word) = frame.planned_element(stage, base, key) {
        return Some(word);
    }
    let miss = frame.miss();
    let object = frame.tagged(stage, base);
    let view = match frame.kept_view(stage, object, false) {
        Some(view) => view,
        None => match frame.proved_view(stage, (base, object), false) {
            Some(view) => {
                let word = frame.key_word(stage, key)?;
                let (view, index) = span_access(stage, view, word);
                return read_element(stage, view, index, miss);
            }
            // A frame that keeps no views reads the element of any backing in place.
            None if frame.reads_any_backing() => {
                return read_any_backing(stage, frame, object, key, miss);
            }
            None => ElementView::Dense(prove_and_keep(stage, frame, object, false, miss)?),
        },
    };
    read_view(stage, frame, view, object, key, miss)
}

/// `ElementRead`: the present element, else the VM's indexed read where the frame takes it
/// (`ElementFrame::element_load`).
#[inline(always)]
fn read_step<const KIND: u16, S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    base: Register,
    key: Operand,
    destination: Register,
) -> Step<S::Word, F::Control> {
    if const { super::op_kind::admits(KIND, &[super::op_kind::ELEMENT_READ]) } {
        match read(stage, frame, base, key) {
            Some(word) => Step::Value(word),
            None => load_element(stage, frame, (Operand::register(base), key), destination),
        }
    } else {
        unreachable!()
    }
}

/// `ElementReadOperand`: the VM's indexed read of an operand base.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn load_operand_step<const KIND: u16, S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    base: Operand,
    key: Operand,
) -> Step<S::Word, F::Control> {
    if const { super::op_kind::admits(KIND, &[super::op_kind::ELEMENT_READ_OPERAND]) } {
        load_element(stage, frame, (base, key), destination)
    } else {
        unreachable!()
    }
}

/// `ElementWrite`: the present element replaced, else the VM's keyed store where the frame takes
/// it (`ElementFrame::element_store`).
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn write_step<const KIND: u16, S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    value: Register,
    base: Register,
    key: Register,
    strict: bool,
) -> Step<S::Word, F::Control> {
    if const { super::op_kind::admits(KIND, &[super::op_kind::ELEMENT_WRITE]) } {
        match write(stage, frame, (value, base, key)) {
            Some(word) => Step::Value(word),
            None => store_element(stage, frame, (base, key, value), strict),
        }
    } else {
        unreachable!()
    }
}

/// The VM's indexed read of `base[key]` into `destination`, which the frame takes where the dense
/// arm leaves it and it makes general loads (`general_loads`): a frame that makes none leaves here, in
/// line, so the cold call never takes it, and a row whose frame never escapes keeps it in registers.
#[inline(always)]
fn load_element<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: (Operand, Operand),
    destination: Register,
) -> Step<S::Word, F::Control> {
    if !frame.general_loads() {
        return Step::Unresolved;
    }
    element_load_call(stage, frame, operands, destination)
}

/// `load_element`'s call-out.
#[cold]
#[cfg_attr(not(stencil_build), inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn element_load_call<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (base, key): (Operand, Operand),
    destination: Register,
) -> Step<S::Word, F::Control> {
    stage.heap_read();
    stage.call(CallKind::Guest);
    let answer = frame.element_load(stage, [base, key], destination);
    super::callout::defining(stage, frame, answer, Some(destination))
}

/// The VM's keyed store of `object[index] = value`, which the frame takes where the dense arm
/// leaves it and it makes general stores (`general_stores`): a frame that makes none leaves here, in
/// line, as `load_element`'s does.
#[inline(always)]
fn store_element<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operands: (Register, Register, Register),
    strict: bool,
) -> Step<S::Word, F::Control> {
    if !frame.general_stores() {
        return Step::Unresolved;
    }
    element_store_call(stage, frame, operands, strict)
}

/// `store_element`'s call-out.
#[cold]
#[cfg_attr(not(stencil_build), inline(never))]
#[cfg_attr(stencil_build, inline(always))]
fn element_store_call<S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (object, index, value): (Register, Register, Register),
    strict: bool,
) -> Step<S::Word, F::Control> {
    let store = super::KeyedStore {
        object,
        index,
        value,
        strict,
    };
    frame
        .element_store(stage, store)
        .map_or(Step::Unresolved, Step::Value)
}

/// The element rows of an operation no element row admits: the frame's catch-all arm.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn unlisted_step<const KIND: u16, S: NumericStage, F: ElementFrame<S>>() -> Step<S::Word, F::Control>
{
    if const {
        super::op_kind::outside(
            KIND,
            &[
                super::op_kind::ELEMENT_READ,
                super::op_kind::ELEMENT_READ_OPERAND,
                super::op_kind::ELEMENT_WRITE,
            ],
        )
    } {
        Step::Unresolved
    } else {
        unreachable!()
    }
}

/// The element rows of `step`: the word each produces, or `Unresolved` where the frame holds
/// no array records or no host path for what the dense arm leaves.
#[inline(always)]
pub(super) fn step_of<const KIND: u16, S: NumericStage, F: ElementFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::ElementRead {
            base,
            key,
            destination,
        } => read_step::<KIND, S, F>(stage, frame, base, key, destination),
        Operation::ElementReadOperand {
            destination,
            base,
            key,
        } => load_operand_step::<KIND, S, F>(stage, frame, destination, base, key),
        Operation::ElementWrite {
            value,
            base,
            key,
            strict,
        } => write_step::<KIND, S, F>(stage, frame, value, base, key, strict),
        Operation::Move { .. } | Operation::LoadConst { .. } | Operation::LoadLocalPlain { .. } |
        Operation::StoreLocalPlain { .. } | Operation::LoadLocalChecked { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::LoadThis { .. } |
        Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::RequireIteratorResult { .. } |
        Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } |
        Operation::TypeofTest { .. } | Operation::TypeofString { .. } |
        Operation::IndexWrite { .. } | Operation::AddSite { .. } | Operation::NamingSite { .. } |
        Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
        Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
        Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
        Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
        Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
        Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
        Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
        Operation::GuardStores { .. } | Operation::BackEdge { .. } |
        Operation::IndexSetHelper { .. } | Operation::LoadName { .. } | Operation::Void { .. } |
        Operation::Unary { .. } | Operation::PropertyKey { .. } | Operation::Equality { .. } |
        Operation::Binary { .. } | Operation::LoadEnvLocal { .. } |
        Operation::StoreEnvLocal { .. } | Operation::ArgumentsLength { .. } |
        Operation::ArgumentGet { .. } | Operation::CloneEnv { .. } |
        Operation::GlobalTypeof { .. } | Operation::SetFunctionName { .. } |
        Operation::GlobalWrite { .. } | Operation::GlobalLexicalLoad { .. } |
        Operation::GlobalLexicalStore { .. } | Operation::Protocol { .. } |
        Operation::ForInNext { .. } | Operation::EnumeratedGet { .. } |
        Operation::FieldStoreMiss { .. } | Operation::IteratorCleanupPush { .. } |
        Operation::IteratorCleanupPop { .. } | Operation::StringCaseIndex { .. } |
        Operation::Suspend { .. } | Operation::Nop { .. } | Operation::GetField { .. } |
        Operation::SetField { .. } | Operation::StoreField { .. } |
        Operation::FieldGetHost { .. } | Operation::FieldAdd { .. } | Operation::Delete { .. } |
        Operation::IndexGetHost { .. } | Operation::Call { .. } | Operation::SpreadCall { .. } |
        Operation::SuperCall { .. } | Operation::Return { .. } | Operation::Throw { .. } |
        Operation::IncDecLocal { .. } | Operation::LoadCapture { .. } |
        Operation::StoreCapture { .. } | Operation::CompareJump { .. } |
        Operation::WasmFloat { .. } | Operation::WasmInt { .. } | Operation::WasmJump { .. } |
        Operation::BranchTable { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. } => unlisted_step::<KIND, S, F>(),
    }
}

/// The interpreter's replacement of the present element `index` of a direct array among the array
/// records at `records` with `value`, which the caller's gate proved needs no barrier log: the
/// row's store arm without a frame; `false` for any other base, a backing or array that is not
/// the array's own to write in place, a hole or an index past the elements.
#[inline(always)]
pub(crate) fn concrete_record_replace(
    records: *const crate::heap::ArrayObject,
    base: crate::Value,
    index: usize,
    value: crate::Value,
) -> bool {
    let mut stage = Concrete::new(core::ptr::null());
    prove_view(&mut stage, records as u64, None, base.to_bits(), true, ())
        .and_then(|view| replace_present(&mut stage, view, index as u64, value.to_bits(), ()))
        .is_some()
}
