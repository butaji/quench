//! The decode dispatch of `Operation`: `decode` routes each catalog decoder to its family, then the
//! completion split, the literal and flow records, and the call record.

use super::*;

const ZERO: u16 = 0;

impl<W, P> Operation<W, P> {
    /// The staged operation `instruction` denotes, with the operands the catalog fixes and the
    /// tables of `context` its operands index, by the decoder the catalog names for its opcode
    /// (`Op::staged`). `None` where the opcode has no staged operation, or where its constant or
    /// method site is not available to this tier: the caller then takes its own exact path. The
    /// heap operations are the frame's (`Frame::field_read`); a tier decodes those itself.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Self> {
        let decoder = instruction.op().staged()?;
        match decoder {
            Decoder::Flow => Self::decode_flow(instruction, context),
            Decoder::WasmFloat
            | Decoder::WasmInt
            | Decoder::WasmJump
            | Decoder::WasmState
            | Decoder::WasmMemory
            | Decoder::WasmVector => Self::decode_wasm(decoder, instruction, context),
            _ => Self::decode_other(decoder, instruction, context),
        }
    }

    /// The decoders `decode` routes beyond flow and Wasm: the local, generic, value, property, element, call and
    /// name rows, and the counted loop. The proved, literal and lane rows are the tier's own (`decode_literal`,
    /// `decode_lane`), so none here.
    // Keep the catalog decoder constant through this split so a residual row
    // contains only its own family and never constructs the full operation.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_other(decoder: Decoder, instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Self> {
        match decoder {
            Decoder::Local => Self::decode_local(instruction),
            Decoder::Generic => Self::decode_generic(instruction),
            Decoder::Value => Self::decode_value(instruction),
            Decoder::Property => Self::decode_property(instruction),
            Decoder::Element => Self::decode_element(instruction),
            Decoder::Call => Self::decode_call(instruction, context),
            Decoder::Names => names::decode(instruction),
            Decoder::CountedLoop => {
                crate::staged::CountedLoop::decode(instruction).map(Self::CountedLoop)
            }
            Decoder::Proved | Decoder::Literal | Decoder::Lane => None,
            Decoder::Flow | Decoder::WasmFloat | Decoder::WasmInt | Decoder::WasmJump
            | Decoder::WasmState | Decoder::WasmMemory | Decoder::WasmVector => {
                unreachable!("a decoder `decode` routes elsewhere")
            }
        }
    }

    /// Both halves of projection decode the same row with their respective
    /// allocation and name proofs. A zero-result return still carries the
    /// ordinary register value. Only its count needs the general VM path.
    pub fn decode_projected<A: FnMut() -> P>(
        instruction: WideInstruction,
        context: DecodeContext<'_>,
        (allocation, name): (A, P),
        unobserved_count: bool,
    ) -> Option<Self> {
        match instruction.op().staged()? {
            Decoder::Literal => Self::decode_literal(instruction, allocation),
            Decoder::Proved => Self::decode_load_name(instruction, name),
            Decoder::Flow if unobserved_count => Self::flow(instruction, context),
            Decoder::CountedLoop | Decoder::Flow | Decoder::Local | Decoder::Generic |
            Decoder::Value | Decoder::Property | Decoder::Element |
            Decoder::Call | Decoder::Names | Decoder::WasmInt |
            Decoder::WasmFloat | Decoder::WasmJump | Decoder::WasmState |
            Decoder::WasmMemory | Decoder::WasmVector | Decoder::Lane => Self::decode(instruction, context),
        }
    }

    /// The Wasm operations of `decode`, by their catalog decoder `decoder` (one of the Wasm decoders): each reads
    /// its record's wide fields, and the state, memory and vector decoders the table of `context` too.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_wasm(
        decoder: Decoder,
        instruction: WideInstruction,
        context: DecodeContext<'_>,
    ) -> Option<Self> {
        match decoder {
            Decoder::WasmFloat => Self::decode_wasm_float(instruction),
            Decoder::WasmInt => Self::decode_wasm_int(instruction),
            Decoder::WasmJump => Self::decode_wasm_jump(instruction),
            Decoder::WasmState => Self::decode_wasm_state(instruction, context),
            Decoder::WasmMemory => Self::decode_wasm_access(instruction, context),
            Decoder::WasmVector => Self::decode_wasm_vector(instruction, context),
            _ => None,
        }
    }

    /// Whether the packed step helper runs this operation directly (`dispatch_fast::family_helpers`): its
    /// direct arm reads the operands from the running frame and declines, before any effect, where the
    /// general step decides. Only the operations whose arms are shared with `Vm::step` and whose miss the
    /// site's feedback can gate qualify (`write_binary_result`; element sites record `OperandKinds::DENSE`
    /// and `TYPED`; field sites have no direct arm yet).
    pub fn direct_helper(&self) -> bool {
        matches!(
            self,
            Self::Binary { .. }
                | Self::ElementRead { .. }
                | Self::ElementWrite { .. }
                | Self::GetField { .. }
                | Self::SetField { .. }
                | Self::LogicalNot { .. }
                | Self::TypeofIndex { .. }
        )
    }

    /// The register an element access indexes (`ElementRead`, `ElementWrite`), if this is one: a frame local's base
    /// (`ElementReadOperand`) is no register.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn element_base(&self) -> Option<Register> {
        match self {
            Self::ElementRead { base, .. } | Self::ElementWrite { base, .. } => Some(*base),
            plain_operation_arms!() | Operation::RequireIteratorResult { .. } |
            Operation::LogicalNot { .. } | Operation::TypeofIndex { .. } | Operation::LoadName { .. } |
            Operation::Binary { .. } | Operation::GlobalTypeof { .. } | Operation::GetField { .. } |
            Operation::SetField { .. } | Operation::WasmJump { .. } | Operation::BranchTable { .. } |
            Operation::Prologue { .. } | Operation::BodyEntry { .. } => None,
        }
    }

    /// The Wasm i32 jumps of `decode` (`Decoder::WasmJump`), from any record's wide fields
    /// (`Fields::wide`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_wasm_jump(instruction: WideInstruction) -> Option<Self> {
        WasmJump::decode(instruction)
            .map(Self::WasmJump)
            .or_else(|| BranchTable::decode(instruction).map(Self::BranchTable))
    }

    /// The Wasm integer operations of `decode` (`Decoder::WasmInt`), from a record's wide fields.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_wasm_int(instruction: WideInstruction) -> Option<Self> {
        wasm_int::decode(instruction).map(Self::WasmInt)
    }

    /// The staged operation `instruction` makes apart from how its result completes the frame
    /// (its result flags: a return, a `this` write), and those flags. A tier that completes a
    /// record's result itself asks this instead of naming the opcode; `decode` alone stays the
    /// operation with no completion.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_completed(
        instruction: WideInstruction,
        context: DecodeContext<'_>,
    ) -> Option<(Self, crate::bytecode::RowCompletion)> {
        let (plain, flags) = Self::completion_split(instruction)?;
        Some((Self::decode(plain, context)?, flags))
    }

    /// `decode_completed` of the literal operations (`decode_literal_with`) under the tier's `proof`, with the
    /// superinstruction parts `parts` of `decode_literal_with`: the operation and the flags its record completes
    /// the frame by.
    #[inline]
    pub fn decode_literal_completed_with<F: FnMut() -> P>(
        instruction: WideInstruction,
        parts: Option<[WideInstruction; 4]>,
        proofs: F,
    ) -> Option<(Self, crate::bytecode::RowCompletion)> {
        let (plain, flags) = Self::completion_split(instruction)?;
        Some((Self::decode_literal_with(plain, parts, proofs)?, flags))
    }

    /// The record `instruction` is without its completion flags, and those flags: a return, or a `this` write.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn completion_split(
        instruction: WideInstruction,
    ) -> Option<(WideInstruction, crate::bytecode::RowCompletion)> {
        let completion = instruction.op().result_layout().completion(instruction.result_flags())?;
        // Every allowed flag is a completion or the numeric local target, which the row's caller writes
        // (`writes_numeric_local`), so the plain record carries none of them.
        let plain = if instruction.result_flags() != 0 {
            instruction.without_result_flags()
        } else {
            instruction
        };
        Some((plain, completion))
    }

    /// The environment, global and iteration operations of `decode` (`Decoder::Names`), from a
    /// record's wide fields (`Fields::wide`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_names(instruction: WideInstruction) -> Option<Self> {
        names::decode(instruction)
    }

    /// The opcode of an element definition, which `decode_literal_with` reads as `DefineElement`
    /// (its `DefineArrayElement` arm): the row a tier's literal step matches on.
    pub const DEFINE_ELEMENT_OP: Op = Op::DefineArrayElement;

    /// The literal operations of `decode` (`Decoder::Literal`) under the tier's `proof` of the
    /// allocation: the allocation a literal, closure or constant array record makes
    /// (`Allocation::decode`, which an array literal's element definitions do not change: the
    /// array is a hole array and each definition is `DefineElement`), and an element definition.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_literal<F: FnMut() -> P>(instruction: WideInstruction, proofs: F) -> Option<Self> {
        Self::decode_literal_with(instruction, None, proofs)
    }

    /// `decode_literal`, where `parts` are the four records of the superinstruction a
    /// `SuperConstArrayObject2` record names (the program's table entry); `None` for any other record,
    /// and for a pair whose `parts` are none. `proofs` supplies one proof per allocation the record
    /// makes (a single allocation asks once, a pair asks once per allocation), since a proof is linear.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_literal_with<F: FnMut() -> P>(
        instruction: WideInstruction,
        parts: Option<[WideInstruction; 4]>,
        mut proofs: F,
    ) -> Option<Self> {
        match instruction.op() {
            Op::DefineArrayElement => Some(Self::DefineElement {
                array: instruction.register_b(),
                index: instruction.imm(),
                value: instruction.register_a(),
            }),
            Op::SuperConstArrayObject2 => {
                let pair = super::superinstructions::ConstArrayPair::decode(
                    instruction,
                    parts?,
                    proofs,
                )?;
                Some(Self::SuperConstArrayObject2(pair))
            }
            _ => {
                let (destination, allocation) = Allocation::decode(instruction, &[])?;
                Some(Self::Allocate {
                    destination,
                    allocation,
                    proof: proofs(),
                })
            }
        }
    }

    /// The register moves and control transfers of `decode`, from any record a tier holds
    /// (`Fields`): the one flow decoder, the bytecode's and the lane's alike.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_flow<F: Fields>(instruction: F, context: DecodeContext<'_>) -> Option<Self> {
        // General returns must settle the count in Vm::settle_return_count.
        if instruction.op() == Op::Return && instruction.wide().returns_no_values() {
            return None;
        }
        Self::flow(instruction, context)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn flow<F: Fields>(instruction: F, context: DecodeContext<'_>) -> Option<Self> {
        Some(match instruction.op() {
            Op::Await | Op::Yield | Op::YieldStar => {
                return Self::decode_suspend(instruction.wide());
            }
            Op::Move => Self::Move {
                destination: instruction.result_register(),
                source: instruction.register_b(),
            },
            Op::LoadConst => Self::LoadConst {
                destination: instruction.result_register(),
                constant: instruction.constant(context)?,
            },
            Op::Jump => Self::Jump,
            Op::JumpFalse => Self::decode_conditional_jump(instruction, false),
            Op::JumpTrue => Self::decode_conditional_jump(instruction, true),
            Op::Throw => Self::Throw {
                source: instruction.register_a(),
            },
            Op::Nop => Self::Nop,
            _ => Self::Return {
                source: instruction.register_a(),
            },
        })
    }

    /// A conditional jump on register A, of the polarity `taken` and the truth rule of field B.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_conditional_jump<F: Fields>(instruction: F, taken: bool) -> Self {
        Self::JumpIf {
            register: instruction.register_a(),
            taken,
            truth: TruthRule::from_flag(u16::from(
                instruction
                    .boolean_field(crate::bytecode::InstructionField::B)
                    .unwrap_or(false),
            )),
        }
    }

    /// The destination and constant index of an instruction `decode_flow` reads as `LoadConst`,
    /// for a tier that holds its constants in a table of its own (the b-jit's Numbers): the
    /// same decode, with the constant left for the tier to look up.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_constant_load(instruction: WideInstruction) -> Option<(Register, usize)> {
        super::loads_constant(instruction.op())
            .then(|| (instruction.result_register(), instruction.constant_index()))
    }

    /// The lane's own rows (`Decoder::Lane`): a string-case index over the constants the record names, and the
    /// tier prologue and body entry records.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_lane(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::StringCaseIndex => Self::StringCaseIndex {
                destination: instruction.result_register(),
                source: instruction.register_c(),
                start: instruction.imm(),
                count: instruction.element_count(),
            },
            Op::TierPrologue => Self::Prologue {
                function: instruction.imm(),
                parameters: instruction.a(),
            },
            Op::BodyEntry => Self::BodyEntry {
                function: instruction.imm(),
                binds_this: instruction.b() != 0,
            },
            _ => return None,
        })
    }

    /// The record the `Op::Move` arm of `decode_flow` reads as `Move { destination: a, source: b }`:
    /// that arm's inverse, which a tier's rewrite writes a copy with.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn encode_move(a: Register, b: Register) -> WideInstruction {
        let record = WideInstruction::new(Op::Move, a.raw(), b.raw(), ZERO, 0);
        debug_assert!(Operation::<u64, ()>::of(record)
            .and_then(Operation::as_move)
            .is_some_and(|m| m.destination == record.result_register() && m.source == b));
        record
    }

    /// The record the `Op::Jump` arm of `decode_flow` reads as `Jump`, to the PC `target` (the field
    /// the decode leaves to the dispatcher).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn encode_jump(target: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::Jump, ZERO, ZERO, ZERO, target);
        debug_assert!(
            Operation::<u64, ()>::of(record).and_then(Operation::as_jump).is_some()
                && record.imm() == target
        );
        record
    }

    /// The record the `Op::Nop` arm of `decode_flow` reads as `Nop`: a marker a rewrite leaves or a
    /// slot a residual clears.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn encode_nop() -> WideInstruction {
        let record = WideInstruction::new(Op::Nop, ZERO, ZERO, ZERO, 0);
        debug_assert!(Operation::<u64, ()>::of(record).and_then(Operation::as_nop).is_some());
        record
    }

    /// The call operations of `decode`: a call or construction through its forms (`Invocation`),
    /// except `super(...)`, whose arguments the VM gathers (`spread`). Inlined: a call row decodes
    /// its record on every run, which its constant opcode folds only once the decode is in place.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_call(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Self> {
        if super::constructs(instruction.op()) && instruction.is_super_construct() {
            return spread::decode(instruction);
        }
        Some(Self::Call(CallOperation::Site(Invocation::of(
            instruction,
            context,
        )?)))
    }

    /// The plain call record `decode_call` reads as a call site: callee in `b`, result in `a`,
    /// receiver and arguments from `c` as `imm` lays them out.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn encode_call(a: Register, b: Register, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::Call, a.raw(), b.raw(), c, imm);
        debug_assert!(Operation::<u64, ()>::of(record).and_then(Operation::as_call).is_some());
        record
    }

    /// The construction record `decode_call` reads, over the operands of an original construction.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn encode_construct(a: Register, b: Register, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::Construct, a.raw(), b.raw(), c, imm);
        debug_assert!(Operation::<u64, ()>::of(record)
            .is_some_and(|op| op.as_call().is_some() || op.as_super_call().is_some()));
        record
    }

    /// Whether an opcode index is the plain call `encode_call` writes: the stop the inliner takes
    /// over once the call site is hot.
    #[inline]
    pub const fn is_call_index(opcode: u16) -> bool {
        opcode == crate::bytecode::index::CALL
    }

    /// The record `decode_get_field` reads as `GetField`: a named read into `a` through the base in
    /// `b`, the lookup in `c` and the atom in `imm`. A record whose `a` carries result flags is one
    /// the decode leaves to the frame, as it leaves any such read.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn encode_get_field(a: Register, b: Register, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::GetField, a.raw(), b.raw(), c, imm);
        debug_assert!(
            record.result_flags() != 0
                || record.field_lookup().is_none()
                || Operation::<u64, ()>::of(record)
                    .and_then(Operation::as_get_field)
                    .is_some_and(|g| g.destination == record.result_register())
        );
        record
    }

    /// The record the field-store arm of `decode_property` reads as `SetField` of `a` into the
    /// object in `b`, through the lookup in `c` and atom `imm`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn encode_set_field(a: Register, b: Register, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::SetField, a.raw(), b.raw(), c, imm);
        debug_assert!(Self::stores_field(record, a));
        record
    }

    /// The record the field-store arm of `decode_property` reads as the `SetField` of `a` into the
    /// `this` field named by the site in `c` and atom `imm`: the sink of a fused read.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn encode_set_this_field(a: Register, b: Register, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::SetThisField, a.raw(), b.raw(), c, imm);
        debug_assert!(Self::stores_field(record, a));
        record
    }

    /// Whether `record` decodes as the field store of `value` with the atom and site it holds.
    fn stores_field(record: WideInstruction, value: Register) -> bool {
        Operation::<u64, ()>::of(record)
            .and_then(Operation::as_set_field)
            .is_some_and(|s| s.value == value
                && s.atom == record.atom_index()
                && s.site == record.cache_site_index())
    }

    /// The record the `Op::LoadCapture` arm of `decode_value` reads as `LoadCapture` into `a` at the
    /// depth and slot `imm` names; a record whose `a` carries result flags the decode leaves to the frame.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn encode_load_capture(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::LoadCapture, a.raw(), b, c, imm);
        debug_assert!(
            record.result_flags() != 0
                || Operation::<u64, ()>::of(record)
                    .and_then(Operation::as_load_capture)
                    .is_some_and(|l| l.destination == record.result_register()
                        && l.depth == record.capture_depth()
                        && l.slot == record.capture_slot())
        );
        record
    }
}

impl Operation<u64, ()> {
    /// The staged operation `instruction` denotes for a VM row or a call-out: `decode`, with the decoders
    /// `decode` leaves to the tier routed here too. A name read decodes under the frame's proof (`()`), and
    /// a lane's own row (`decode_lane`) decodes as it is.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_routed(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Self> {
        match instruction.op().staged()? {
            Decoder::Proved => Self::decode_load_name(instruction, ()),
            Decoder::Lane => Self::decode_lane(instruction),
            _ => Self::decode(instruction, context),
        }
    }

    /// `decode_routed` with the result flags it completes its frame by (`completion_split`). A record whose
    /// layout allows no flags, or that carries none, decodes as it is.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode_routed_completed(
        instruction: WideInstruction,
        context: DecodeContext<'_>,
    ) -> Option<(Self, crate::bytecode::RowCompletion)> {
        if instruction.result_flags() == 0
            || instruction.op().result_layout().allowed_flags() == 0
        {
            return Self::decode_routed(instruction, context)
                .map(|operation| (operation, crate::bytecode::RowCompletion::Continue));
        }
        let (plain, completion) = Self::completion_split(instruction)?;
        Some((Self::decode_routed(plain, context)?, completion))
    }
}
