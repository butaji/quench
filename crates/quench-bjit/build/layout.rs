//! Row layout at build time. LLVM places the cold exits of a row after its hot successor jump,
//! which the stitcher could then not drop when the next row follows. Each row is decoded, its
//! cold `jmp HOLE` trampolines folded into the branches that reach them (`jcc L; ..; L: jmp
//! EXIT` becomes `jcc EXIT`), and its code split in two: the hot part (the entry run and the
//! run ending in that jump, so that jump is the hot part's last instruction) and the cold
//! part (every other run). Both are re-encoded by `iced_x86`'s block encoder, which widens a
//! short branch where its target moved. The stitcher places every row's cold part after all hot
//! parts, so a branch between the two parts is a rel32 whose relocation names the target's
//! offset in the row's own code (`LOCAL`).
//!
//! An instruction with a relocation (a hole branch, a `movabs`, a 32-bit immediate) is emitted
//! as its own bytes, so its relocation offsets move with it unchanged. A row that does not
//! decode into runs ending in unconditional jumps, or does not re-encode, keeps its built bytes.

use iced_x86::{
    BlockEncoder, BlockEncoderOptions, BlockEncoderResult, Decoder, DecoderOptions, FlowControl,
    Instruction, InstructionBlock, Mnemonic,
};

/// A relocation as `build.rs` reads it: (offset, class, hole index, addend).
pub(crate) type Reloc = (u16, u8, u8, i32);

use crate::class::{JMP_REL32, LOCAL as LOCAL_INDEX, NEXT, REL32 as SUCCESSOR, REL32_BYTES};

/// The hole index of a successor relocation to the row's own code (`class::LOCAL`), as a relocation tuple carries it.
pub(crate) const LOCAL: u8 = LOCAL_INDEX as u8;

const BITNESS: u32 = 64;
/// Where the decoder puts the built code: not zero, which the encoder reads as "no address".
const ORIGINAL_BASE: u64 = 1 << 20;
/// Where the encoder puts the parts: far enough apart that a branch between them stays rel32.
const HOT_BASE: u64 = 0;
const COLD_BASE: u64 = 1 << 30;
/// The pc-relative addend of a rel32 field that ends its instruction.
#[cfg(test)]
const REL32_ADDEND: i32 = -(REL32_BYTES as i32);
const JMP_LEN: usize = 1 + REL32_BYTES;
/// The new offset iced's encoder reports for an instruction it places no unique offset for.
const NO_NEW_OFFSET: u32 = u32::MAX;
const JCC_ESCAPE: u8 = 0x0f;
const JCC_NEAR_BASE: u8 = 0x80;
const CONDITION_MASK: u8 = 0x0f;
const JCC_NEAR: std::ops::RangeInclusive<u8> = JCC_NEAR_BASE..=JCC_NEAR_BASE + CONDITION_MASK;
const JCC_LEN: usize = 2 + REL32_BYTES;

/// A row's code split into its hot part (`..hot_len`, ending in `jmp HOLE_NEXT`) and cold part.
pub(crate) struct Layout {
    pub(crate) code: Vec<u8>,
    pub(crate) relocs: Vec<Reloc>,
    pub(crate) hot_len: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Flow {
    Plain,
    /// An unconditional jump: to an instruction of the row, or (`None`) through a hole.
    Jump(Option<u64>),
    /// A conditional branch, as `Jump`.
    Branch(Option<u64>),
}

/// Existing fields borrow the row's sorted storage. Folding a branch
/// synthesizes exactly one field, which the branch owns.
enum Fields<'a> {
    Original(&'a [Reloc]),
    Folded(Reloc),
}

struct Op<'a> {
    fields: Fields<'a>,
    instr: Instruction,
    flow: Flow,
}

pub(crate) fn continues(r: &Reloc) -> bool {
    Tail::Next.targets(r)
}

/// Only a composable successor can be a fallthrough. Exit stubs and
/// local relocations are never candidates.
#[derive(Clone, Copy)]
#[repr(u32)]
enum Tail {
    Next = NEXT,
    Taken = crate::class::TAKEN,
}

impl Tail {
    fn targets(self, r: &Reloc) -> bool {
        r.1 == SUCCESSOR && u32::from(r.2) == self as u32
    }

    fn ends(self, flow: Flow, fields: &[Reloc]) -> bool {
        flow == Flow::Jump(None) && fields.iter().any(|r| self.targets(r))
    }
}

impl Op<'_> {
    fn relocs(&self) -> &[Reloc] {
        match &self.fields {
            Fields::Original(fields) => fields,
            Fields::Folded(field) => std::slice::from_ref(field),
        }
    }

    fn target(&self) -> Option<u64> {
        match self.flow {
            Flow::Jump(target) | Flow::Branch(target) => target,
            Flow::Plain => None,
        }
    }
}

pub(crate) fn continuation(flow: Flow, fields: &[Reloc]) -> bool {
    Tail::Next.ends(flow, fields)
}

/// The flow of a hole instruction, read from its bytes.
pub(crate) fn hole_flow(bytes: &[u8]) -> Flow {
    match bytes {
        [JMP_REL32, ..] if bytes.len() == JMP_LEN => Flow::Jump(None),
        [JCC_ESCAPE, condition, ..] if JCC_NEAR.contains(condition) && bytes.len() == JCC_LEN => {
            Flow::Branch(None)
        }
        _ => Flow::Plain,
    }
}

fn flow_of(instr: &Instruction) -> Option<Flow> {
    if instr.is_jmp_short_or_near() {
        return Some(Flow::Jump(Some(instr.near_branch_target())));
    }
    if instr.is_jcc_short_or_near() {
        return Some(Flow::Branch(Some(instr.near_branch_target())));
    }
    (!leaves_row(instr)).then_some(Flow::Plain)
}

/// Whether an instruction ends a row or leaves it other than by a direct jump: any flow change that is
/// not a near or short `jmp`/`jcc` (returns, calls, interrupts, exceptions, indirect and `loop`/`jrcxz`
/// branches). `hlt` changes no flow, so it is named.
fn leaves_row(instr: &Instruction) -> bool {
    instr.flow_control() != FlowControl::Next || instr.mnemonic() == Mnemonic::Hlt
}

/// A row borrows the shard's instruction buffer until validation and layout finish.
/// Only a decoded row can enter layout, which consumes it to reuse the storage.
pub(crate) struct Decoded<'a> {
    code: &'a [u8],
    buffer: &'a mut Vec<Instruction>,
}

impl<'a> Decoded<'a> {
    pub(crate) fn read(buffer: &'a mut Vec<Instruction>, code: &'a [u8]) -> Self {
        buffer.clear();
        let decoder = Decoder::with_ip(BITNESS, code, ORIGINAL_BASE, DecoderOptions::NONE);
        buffer.extend(decoder);
        Self { code, buffer }
    }

    pub(crate) fn instructions(&self) -> &[Instruction] {
        self.buffer
    }

    /// Reuse the drained decoder storage for the encoder. Rows without a
    /// continuation keep their built bytes.
    pub(crate) fn reorder(self, relocs: &[Reloc]) -> Option<Layout> {
        if !relocs.iter().any(continues) {
            return None;
        }
        let mut fields = relocs.to_vec();
        let mut ops = operations(self.code, self.buffer, &mut fields)?;
        let tail = entry_tail(&ops);
        fold_trampolines(&mut ops, tail);
        assemble(&ops, placement(&ops, tail)?, self.buffer, tail)
    }
}

/// A relocation fixes the instruction's bytes. One DeclareByte can hold
/// all 15 bytes of any x86 instruction, keeping one encoder offset per op.
fn fixed(ip: u64, bytes: &[u8]) -> Instruction {
    let mut data = Instruction::with_declare_byte(bytes).expect("one x86 instruction");
    data.set_ip(ip);
    data
}

fn operations<'a>(
    code: &[u8],
    decoded: &mut Vec<Instruction>,
    mut fields: &'a mut [Reloc],
) -> Option<Vec<Op<'a>>> {
    // Object formats need not list relocations in instruction order.
    fields.sort_by_key(|r| r.0);
    let mut ops = Vec::with_capacity(decoded.len());
    for instr in decoded.drain(..) {
        if instr.is_invalid() {
            return None;
        }
        let start = usize::try_from(instr.ip() - ORIGINAL_BASE).ok()?;
        let end = start + instr.len();
        let mut count = 0;
        while count < fields.len() && usize::from(fields[count].0) < end {
            fields[count].0 -= start as u16;
            count += 1;
        }
        let op = if count == 0 {
            Op {
                instr,
                flow: flow_of(&instr)?,
                fields: Fields::Original(&[]),
            }
        } else {
            let bytes = &code[start..end];
            Op {
                instr: fixed(instr.ip(), bytes),
                flow: hole_flow(bytes),
                fields: Fields::Original(fields.split_off_mut(..count)?),
            }
        };
        ops.push(op);
    }
    Some(ops)
}

/// When NEXT occurs only in guards or their trampolines, keep the
/// entry run's TAKEN jump as the tail. Other runs may have the same
/// successor. The stitcher drops only the physically adjacent jump.
fn entry_tail(ops: &[Op]) -> Tail {
    for (at, op) in ops.iter().enumerate() {
        if !matches!(op.flow, Flow::Jump(_)) {
            continue;
        }
        if !Tail::Taken.ends(op.flow, op.relocs()) {
            return Tail::Next;
        }
        for pair in ops[at..].windows(2) {
            if continuation(pair[1].flow, pair[1].relocs())
                && !matches!(pair[0].flow, Flow::Jump(_))
            {
                return Tail::Next;
            }
        }
        return Tail::Taken;
    }
    Tail::Next
}

/// The hole (index, addend) of a lone jump other than the selected tail.
fn trampoline_hole(ops: &[Op], at: usize, tail: Tail) -> Option<(u8, i32)> {
    let op = &ops[at];
    if op.flow != Flow::Jump(None) || at == 0 || !matches!(ops[at - 1].flow, Flow::Jump(_)) {
        return None;
    }
    let reloc = op.relocs().first()?;
    (reloc.1 == SUCCESSOR && !tail.targets(reloc)).then_some((reloc.2, reloc.3))
}

/// `op`'s branch, going through `hole` itself.
fn through_hole(op: &Op, (index, addend): (u8, i32)) -> Op<'static> {
    let bytes: &[u8] = match op.flow {
        Flow::Branch(_) => {
            // iced orders conditions by the low nibble of the Jcc opcode.
            let condition = op.instr.condition_code() as u8 - iced_x86::ConditionCode::o as u8;
            &[JCC_ESCAPE, JCC_NEAR_BASE | condition, 0, 0, 0, 0]
        }
        _ => &[JMP_REL32, 0, 0, 0, 0],
    };
    let field = u16::try_from(bytes.len() - REL32_BYTES).expect("a short instruction");
    Op {
        instr: fixed(op.instr.ip(), bytes),
        fields: Fields::Folded((field, SUCCESSOR, index, addend)),
        flow: hole_flow(bytes),
    }
}

/// Folds each trampoline into the branches that reach it, and drops the ones nothing reaches.
fn fold_trampolines(ops: &mut Vec<Op>, tail: Tail) {
    let holes: Vec<(u64, (u8, i32))> = (0..ops.len())
        .filter_map(|at| Some((ops[at].instr.ip(), trampoline_hole(ops, at, tail)?)))
        .collect();
    if holes.is_empty() {
        return;
    }
    // Every edge into a trampoline is direct. After redirecting those
    // edges it is unreachable, since the preceding op is itself a jump.
    let find = |ip| holes.binary_search_by_key(&ip, |h| h.0).ok();
    ops.retain_mut(|op| {
        if let Some(at) = op.target().and_then(find) {
            *op = through_hole(op, holes[at].1);
        }
        find(op.instr.ip()).is_none()
    });
}

/// Each run ends at an unconditional jump. Only the entry run and the
/// first continuation run stay hot. Both groups retain their original order.
fn placement(ops: &[Op], tail: Tail) -> Option<[Vec<usize>; 2]> {
    let (mut hot, mut cold) = (Vec::new(), Vec::new());
    let mut start = 0;
    let mut continuing = false;
    for (at, op) in ops.iter().enumerate() {
        if !matches!(op.flow, Flow::Jump(_)) {
            continue;
        }
        let next = !continuing && tail.ends(op.flow, op.relocs());
        continuing |= next;
        if start == 0 || next {
            hot.extend(start..=at);
        } else {
            cold.extend(start..=at);
        }
        start = at + 1;
    }
    (continuing && start == ops.len()).then_some([hot, cold])
}

fn encode(
    ops: &[Op],
    placement: &[Vec<usize>; 2],
    buffer: &mut Vec<Instruction>,
) -> Option<Vec<BlockEncoderResult>> {
    for indexes in placement {
        buffer.extend(indexes.iter().map(|&k| ops[k].instr));
    }
    let (hot, cold) = buffer.split_at(placement[0].len());
    let blocks = [
        InstructionBlock::new(hot, HOT_BASE),
        InstructionBlock::new(cold, COLD_BASE),
    ];
    BlockEncoder::encode_slice(
        BITNESS,
        &blocks[..if cold.is_empty() { 1 } else { 2 }],
        BlockEncoderOptions::RETURN_NEW_INSTRUCTION_OFFSETS,
    )
    .ok()
}

impl Layout {
    /// Move existing fields with the instruction. Branches crossing the hot
    /// boundary need a LOCAL relocation because the stitcher separates the parts.
    fn relocate(&mut self, ops: &[Op], address: &[usize], k: usize, end: usize) -> Option<()> {
        let start = address[k];
        for &(offset, class, index, addend) in ops[k].relocs() {
            let field = u16::try_from(start + usize::from(offset)).ok()?;
            self.relocs.push((field, class, index, addend));
        }
        let Some(target) = ops[k].target() else {
            return Some(());
        };
        let to = address[ops.binary_search_by_key(&target, |op| op.instr.ip()).ok()?];
        if (start < self.hot_len) != (to < self.hot_len) {
            if hole_flow(&self.code[start..end]) == Flow::Plain {
                return None;
            }
            let field = end - REL32_BYTES;
            self.code[field..end].fill(0);
            self.relocs.push((
                u16::try_from(field).ok()?,
                SUCCESSOR,
                LOCAL,
                i32::try_from(to).ok()?,
            ));
        }
        Some(())
    }
}

/// Encoder offsets correspond one-to-one to the ops of each part. Reject
/// rewritten instruction sequences for which iced returns no unique offset.
fn assemble(
    ops: &[Op],
    parts: [Vec<usize>; 2],
    buffer: &mut Vec<Instruction>,
    tail: Tail,
) -> Option<Layout> {
    let blocks = encode(ops, &parts, buffer)?;
    let hot_len = blocks.first()?.code_buffer.len();
    let mut address = vec![0; ops.len()];
    let mut code = Vec::new();
    for (indexes, block) in parts.iter().zip(blocks) {
        for (&k, offset) in indexes.iter().zip(block.new_instruction_offsets) {
            let offset = (offset != NO_NEW_OFFSET).then_some(offset)?;
            address[k] = code.len() + usize::try_from(offset).ok()?;
        }
        if code.is_empty() {
            code = block.code_buffer;
        } else {
            code.extend(block.code_buffer);
        }
    }
    let mut layout = Layout {
        code,
        hot_len,
        relocs: Vec::new(),
    };
    let mut end = layout.code.len();
    for k in parts.into_iter().flatten().rev() {
        layout.relocate(ops, &address, k, end)?;
        end = address[k];
    }
    layout.relocs.sort_unstable();
    let ends_in_tail = layout
        .relocs
        .iter()
        .any(|r| tail.targets(r) && usize::from(r.0) + REL32_BYTES == hot_len);
    ends_in_tail.then_some(layout)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reorder(code: &[u8], relocs: &[Reloc]) -> Option<Layout> {
        Decoded::read(&mut Vec::new(), code).reorder(relocs)
    }

    const EXIT0: u8 = 2;
    const TAKEN: u8 = 1;
    const JE_REL8: u8 = 0x74;
    const JE: [u8; 2] = [JCC_ESCAPE, 0x84];
    const JNE: [u8; 2] = [JCC_ESCAPE, 0x85];
    const NOP: u8 = 0x90;
    const INC_EAX: [u8; 2] = [0xff, 0xc0];
    const HOLE_JMP: [u8; JMP_LEN] = [JMP_REL32, 0, 0, 0, 0];
    const NO_FIELD: [u8; REL32_BYTES] = [0; REL32_BYTES];

    fn successor(offset: u16, hole: u8) -> Reloc {
        (offset, SUCCESSOR, hole, REL32_ADDEND)
    }

    #[test]
    fn fields_share_storage_but_use_instruction_relative_offsets() {
        // nop; mov dword ptr [rip + disp32], imm32; jmp NEXT
        let code = [
            NOP, 0xc7, 0x05, 0, 0, 0, 0, 0, 0, 0, 0, JMP_REL32, 0, 0, 0, 0,
        ];
        let field = |offset| (offset, crate::class::ABS32, 0, 0);
        let mut fields = [successor(12, 0), field(7), field(3)];
        let mut buffer = Vec::new();
        let decoded = Decoded::read(&mut buffer, &code);
        let ops = operations(decoded.code, decoded.buffer, &mut fields).unwrap();
        assert!(ops[0].relocs().is_empty());
        assert_eq!(ops[1].relocs(), [field(2), field(6)]);
        assert_eq!(ops[2].relocs(), [successor(1, 0)]);
    }

    #[test]
    fn each_short_condition_folds_with_unsorted_relocations() {
        for condition in 0..=CONDITION_MASK {
            let code = [&[0x70 | condition, 5][..], &HOLE_JMP, &HOLE_JMP].concat();
            let layout = reorder(&code, &[successor(8, EXIT0), successor(3, 0)]).unwrap();
            assert_eq!(&layout.code[..2], &[JCC_ESCAPE, JCC_NEAR_BASE | condition]);
            assert_eq!(layout.relocs, [successor(2, EXIT0), successor(7, 0)]);
        }
    }

    #[test]
    fn guard_miss_to_next_preserves_the_taken_tail() {
        // jne L; nop; jmp TAKEN; L: jmp NEXT
        let code = [&[0x75, 6, NOP][..], &HOLE_JMP, &HOLE_JMP].concat();
        let layout = reorder(&code, &[successor(4, TAKEN), successor(9, 0)]).unwrap();
        assert_eq!(
            layout.code,
            [&JNE[..], &NO_FIELD, &[NOP], &HOLE_JMP].concat()
        );
        assert_eq!(layout.relocs, [successor(2, 0), successor(8, TAKEN)]);
        assert_eq!(layout.hot_len, layout.code.len());
    }

    #[test]
    fn alternate_runs_keep_their_own_jump_to_the_same_successor() {
        // je NEXT; jne L; nop; jmp TAKEN; L: inc eax; jmp TAKEN
        let code = [
            &JE[..],
            &NO_FIELD,
            &JNE,
            &6i32.to_le_bytes(),
            &[NOP],
            &HOLE_JMP,
            &INC_EAX,
            &HOLE_JMP,
        ]
        .concat();
        let fields = [successor(2, 0), successor(14, TAKEN), successor(21, TAKEN)];
        let layout = reorder(&code, &fields).unwrap();
        assert_eq!(layout.hot_len, 18);
        assert_eq!(
            layout.relocs,
            [fields[0], (8, SUCCESSOR, LOCAL, 18), fields[1], fields[2]]
        );
    }

    /// `jne L; nop; jmp NEXT; L: jmp EXIT` becomes `jne EXIT; nop; jmp NEXT`: no cold part.
    #[test]
    fn a_cold_trampoline_folds_into_its_branch() {
        let code = [&JNE[..], &6i32.to_le_bytes(), &[NOP], &HOLE_JMP, &HOLE_JMP].concat();
        let layout = reorder(&code, &[successor(8, 0), successor(13, EXIT0)]).expect("the pattern");
        assert_eq!(
            layout.code,
            [&JNE[..], &NO_FIELD, &[NOP], &HOLE_JMP].concat()
        );
        assert_eq!(layout.relocs, [successor(2, EXIT0), successor(8, 0)]);
        assert_eq!(layout.hot_len, layout.code.len());
    }

    /// A short branch to code behind `jmp NEXT`: the cold code moves to the cold part and the
    /// branch widens to rel32 with a `LOCAL` relocation to it.
    #[test]
    fn a_short_branch_widens_and_the_cold_block_moves() {
        let code = [&[JE_REL8, 6, NOP][..], &HOLE_JMP, &INC_EAX, &HOLE_JMP].concat();
        let layout = reorder(&code, &[successor(4, 0), successor(11, EXIT0)]).expect("the pattern");
        let hot = [&JE[..], &NO_FIELD, &[NOP], &HOLE_JMP].concat();
        assert_eq!(layout.code, [&hot[..], &INC_EAX, &HOLE_JMP].concat());
        assert_eq!(layout.hot_len, hot.len());
        assert_eq!(
            layout.relocs,
            [
                (2, SUCCESSOR, LOCAL, hot.len() as i32),
                successor(8, 0),
                successor(15, EXIT0)
            ]
        );
    }

    /// A cold block between `jmp NEXT` and the trampoline: the trampoline folds away and the
    /// block moves behind the hot part.
    #[test]
    fn a_cold_block_between_the_continuation_and_the_trampoline_moves() {
        let code = [
            &JE[..],
            &19i32.to_le_bytes(),
            &JNE,
            &6i32.to_le_bytes(),
            &[NOP],
            &HOLE_JMP,
            &INC_EAX,
            &HOLE_JMP,
            &HOLE_JMP,
        ]
        .concat();
        let relocs = [successor(14, 0), successor(21, TAKEN), successor(26, EXIT0)];
        let layout = reorder(&code, &relocs).expect("the pattern");
        let hot = [&JE[..], &NO_FIELD, &JNE, &NO_FIELD, &[NOP], &HOLE_JMP].concat();
        assert_eq!(layout.code, [&hot[..], &INC_EAX, &HOLE_JMP].concat());
        let cold_start = hot.len() as i32;
        assert_eq!(
            layout.relocs,
            [
                successor(2, EXIT0),
                (8, SUCCESSOR, LOCAL, cold_start),
                successor(14, 0),
                successor(21, TAKEN)
            ]
        );
    }

    #[test]
    fn a_shard_reuses_storage_across_rejected_and_encoded_rows() {
        let mut buffer = Vec::new();
        let next = [successor(1, 0)];
        for _ in 0..2 {
            let rejected = Decoded::read(&mut buffer, &[NOP, NOP, 0xc3]);
            assert!(rejected.reorder(&[]).is_none());
            let row = Decoded::read(&mut buffer, &HOLE_JMP);
            assert_eq!(row.instructions().len(), 1);
            let layout = row.reorder(&next).unwrap();
            assert_eq!(layout.code, HOLE_JMP);
            assert_eq!(layout.relocs, next);
        }
    }

    /// A row that returns, or has no continuation jump, keeps its built bytes.
    #[test]
    fn other_rows_are_left_alone() {
        assert!(reorder(&[0xc3], &[]).is_none());
        assert!(reorder(&[&[NOP][..], &HOLE_JMP].concat(), &[successor(2, EXIT0)]).is_none());
    }
}
