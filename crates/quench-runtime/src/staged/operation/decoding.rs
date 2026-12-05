//! The decode dispatch of `Operation`: `decode` routes each catalog decoder to its family, then the
//! completion split, the literal and flow records, and the call record.

use super::*;

impl<W, P> Operation<W, P> {
    /// The staged operation `instruction` denotes, with the operands the catalog fixes and the
    /// tables of `context` its operands index, by the decoder the catalog names for its opcode
    /// (`Op::staged`). `None` where the opcode has no staged operation, or where its constant or
    /// method site is not available to this tier: the caller then takes its own exact path. The
    /// heap operations are the frame's (`Frame::field_read`); a tier decodes those itself.
    #[inline(always)]
    pub fn decode(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Self> {
        let decoder = instruction.op().staged()?;
        match decoder {
            Decoder::Flow => Self::decode_flow(instruction, context),
            Decoder::Local => Self::decode_local(instruction),
            Decoder::Generic => Self::decode_generic(instruction),
            Decoder::Value => Self::decode_value(instruction),
            Decoder::Property => Self::decode_property(instruction),
            Decoder::Element => Self::decode_element(instruction),
            Decoder::Call => Self::decode_call(instruction, context),
            Decoder::Names => names::decode(instruction),
            // Under the tier's proof of the allocation (`decode_literal`), so none here. A lane row is the
            // lane's own (`decode_lane`): the plan keeps its generic or exit route for it.
            Decoder::Proved | Decoder::Literal | Decoder::Lane => None,
            Decoder::WasmFloat
            | Decoder::WasmInt
            | Decoder::WasmJump
            | Decoder::WasmState
            | Decoder::WasmMemory
            | Decoder::WasmVector => Self::decode_wasm(decoder, instruction, context),
        }
    }

    /// The Wasm operations of `decode`, by their catalog decoder `decoder` (one of the Wasm decoders): each reads
    /// its record's wide fields, and the state, memory and vector decoders the table of `context` too.
    #[inline]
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

    /// The Wasm i32 jumps of `decode` (`Decoder::WasmJump`), from any record's wide fields
    /// (`Fields::wide`).
    #[inline(always)]
    pub fn decode_wasm_jump(instruction: WideInstruction) -> Option<Self> {
        WasmJump::decode(instruction)
            .map(Self::WasmJump)
            .or_else(|| BranchTable::decode(instruction).map(Self::BranchTable))
    }

    /// The Wasm integer operations of `decode` (`Decoder::WasmInt`), from a record's wide fields.
    #[inline(always)]
    pub fn decode_wasm_int(instruction: WideInstruction) -> Option<Self> {
        wasm_int::decode(instruction).map(Self::WasmInt)
    }

    /// The staged operation `instruction` makes apart from how its result completes the frame
    /// (its result flags: a return, a `this` write), and those flags. A tier that completes a
    /// record's result itself asks this instead of naming the opcode; `decode` alone stays the
    /// operation with no completion.
    #[inline(always)]
    pub fn decode_completed(
        instruction: WideInstruction,
        context: DecodeContext<'_>,
    ) -> Option<(Self, crate::bytecode::Register)> {
        let (plain, flags) = Self::completion_split(instruction)?;
        Some((Self::decode(plain, context)?, flags))
    }

    /// `decode_completed` of the literal operations (`decode_literal_with`) under the tier's `proof`, with the
    /// superinstruction parts `parts` of `decode_literal_with`: the operation and the flags its record completes
    /// the frame by.
    pub fn decode_literal_completed_with(
        instruction: WideInstruction,
        parts: Option<[WideInstruction; 4]>,
        proof: P,
    ) -> Option<(Self, crate::bytecode::Register)> {
        let (plain, flags) = Self::completion_split(instruction)?;
        Some((Self::decode_literal_with(plain, parts, proof)?, flags))
    }

    /// The record `instruction` is without its completion flags, and those flags: a return, or a `this` write.
    #[inline(always)]
    pub(crate) fn completion_split(
        instruction: WideInstruction,
    ) -> Option<(WideInstruction, crate::bytecode::Register)> {
        use crate::bytecode::{RETURN_REGISTER, SET_THIS_REGISTER};
        // The returned flags are the completions only: a return, or a `this` write. A numeric local target
        // is where the result goes, not how it completes, so it is left to the record (`writes_numeric_local`);
        // it shares its bit with the `this` write, and only the layout tells them apart.
        let layout = instruction.op().result_layout();
        let completing = (layout.allowed_flags() & RETURN_REGISTER)
            | if matches!(layout, crate::bytecode::ResultLayout::ReturnableAndThis) {
                SET_THIS_REGISTER
            } else {
                0
            };
        let flags = instruction.result_flags() & completing;
        if instruction.result_flags() & !layout.allowed_flags() != 0 {
            return None;
        }
        // Every allowed flag is a completion or the numeric local target, which the row's caller writes
        // (`writes_numeric_local`), so the plain record carries none of them.
        let plain = if instruction.result_flags() != 0 {
            instruction.without_result_flags()
        } else {
            instruction
        };
        Some((plain, flags))
    }

    /// The destination and constant index of an instruction `decode_flow` reads as `LoadConst`,
    /// for a tier that holds its constants in a table of its own (the b-jit's Numbers): the
    /// same decode, with the constant left for the tier to look up.
    #[inline(always)]
    // HAND-WRITTEN [list LoadConst; dispatches per opcode or row]
    // Why: matches the LoadConst opcode by hand to read its register and constant index, deciding the row here.
    // Delete by: decode the row with Operation decode from the instruction (staged/decode.rs), not an opcode test in this helper.
    pub fn decode_constant_load(instruction: WideInstruction) -> Option<(Register, usize)> {
        (instruction.op() == Op::LoadConst)
            .then(|| (instruction.result_register(), instruction.constant_index()))
    }

    /// The environment, global and iteration operations of `decode` (`Decoder::Names`), from a
    /// record's wide fields (`Fields::wide`).
    #[inline(always)]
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
    #[inline(always)]
    pub fn decode_literal(instruction: WideInstruction, proof: P) -> Option<Self> {
        Self::decode_literal_with(instruction, None, proof)
    }

    /// `decode_literal`, where `parts` are the four records of the superinstruction a
    /// `SuperConstArrayObject2` record names (the program's table entry); `None` for any other record,
    /// and for a pair whose `parts` are none.
    #[inline]
    pub fn decode_literal_with(
        instruction: WideInstruction,
        parts: Option<[WideInstruction; 4]>,
        proof: P,
    ) -> Option<Self> {
        match instruction.op() {
            Op::DefineArrayElement => Some(Self::DefineElement {
                array: instruction.register_b(),
                index: instruction.imm(),
                value: instruction.register_a(),
            }),
            Op::SuperConstArrayObject2 => {
                let pair =
                    super::superinstructions::ConstArrayPair::decode(instruction, parts?, proof)?;
                Some(Self::SuperConstArrayObject2(pair))
            }
            _ => {
                let (destination, allocation) = Allocation::decode(instruction, &[])?;
                Some(Self::Allocate {
                    destination,
                    allocation,
                    proof,
                })
            }
        }
    }

    /// The register moves and control transfers of `decode`, from any record a tier holds
    /// (`Fields`): the one flow decoder, the bytecode's and the lane's alike.
    #[inline(always)]
    // HAND-WRITTEN [list LoadConst; list Nop; dispatches per opcode or row]
    // Why: a per-opcode match that maps Move, LoadConst, jumps and others to their rows by hand.
    // Delete by: the opcode-to-row table in staged/decode.rs should own this match; route through Operation decode instead.
    pub fn decode_flow<F: Fields>(instruction: F, context: DecodeContext<'_>) -> Option<Self> {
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
            Op::JumpFalse => Self::JumpIf {
                register: instruction.register_a(),
                taken: false,
            },
            Op::JumpTrue => Self::JumpIf {
                register: instruction.register_a(),
                taken: true,
            },
            Op::Throw => Self::Throw {
                source: instruction.register_a(),
            },
            Op::Nop => Self::Nop,
            _ => Self::Return {
                source: instruction.register_a(),
            },
        })
    }

    /// The call operations of `decode`: a call or construction through its forms (`Invocation`),
    /// except `super(...)`, whose arguments the VM gathers (`spread`). Inlined: a call row decodes
    /// its record on every run, which its constant opcode folds only once the decode is in place.
    #[inline(always)]
    // HAND-WRITTEN [list Construct]
    // Why: matches Construct with super calls by hand to route them to the spread path before any call row is built.
    // Delete by: a staged call row query (staged/call.rs) should own the super-call split, not this branch.
    pub fn decode_call(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Self> {
        if instruction.op() == Op::Construct && instruction.is_super_construct() {
            return spread::decode(instruction);
        }
        Some(Self::Call(CallOperation::Site(Invocation::of(
            instruction,
            context,
        )?)))
    }

    /// Whether an opcode index is the plain call `encode_call` writes: the stop the inliner takes
    /// over once the call site is hot.
    #[inline(always)]
    // HAND-WRITTEN [list Call]
    // Why: tests a raw opcode index against the plain Call opcode to choose the inliner stop point.
    // Delete by: a row query on the staged call row (staged/call.rs) answers the hot stop, so this raw test goes.
    pub const fn is_call_index(opcode: u16) -> bool {
        opcode == Op::Call as u16
    }
}
