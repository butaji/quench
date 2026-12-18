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

use std::ops::Range;

use iced_x86::{
    Decoder, DecoderOptions, FlowControl, Instruction, Mnemonic,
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

/// A checked row and its relocations. Unchanged rows keep all code in the hot part.
pub(crate) struct TableRow {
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

#[path = "layout/ops.rs"]
mod ops;
use ops::{Fields, Op, Projection};
#[path = "layout/encoding.rs"]
mod encoding;
use encoding::encode_parts;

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

type Trampoline = (u64, (u8, i32));

/// Each shard reuses these buffers.
#[derive(Default)]
pub(crate) struct Scratch {
    instructions: Vec<Instruction>,
    holes: Vec<Trampoline>,
    address: Vec<usize>,
    ops: Vec<Op>,
}

/// A row borrows the shard's buffers until validation and layout finish.
/// Only a decoded row can enter layout, which consumes it to reuse the storage.
pub(crate) struct Decoded<'a> {
    code: &'a [u8],
    scratch: &'a mut Scratch,
}

impl<'a> Decoded<'a> {
    pub(crate) fn read(scratch: &'a mut Scratch, code: &'a [u8]) -> Self {
        scratch.instructions.clear();
        let decoder = Decoder::with_ip(BITNESS, code, ORIGINAL_BASE, DecoderOptions::NONE);
        scratch.instructions.extend(decoder);
        Self { code, scratch }
    }

    pub(crate) fn instructions(&self) -> &[Instruction] {
        &self.scratch.instructions
    }

    /// A short branch within the same run is already minimal. Its target
    /// stays at the same distance when the entire run moves together.
    fn local_short(&self, instr: &Instruction, relocs: &[Reloc]) -> bool {
        let start = instr.ip() - ORIGINAL_BASE;
        let end = instr.next_ip() - ORIGINAL_BASE;
        let before = relocs.partition_point(|r| u64::from(r.0) < start);
        relocs.get(before).is_none_or(|r| u64::from(r.0) >= end)
            && self.instructions().binary_search_by_key(&instr.near_branch_target(), Instruction::ip).is_ok()
    }

    /// A single run ending in NEXT is already hot. Near branches need
    /// fixed successor fields because the encoder could shorten local ones.
    fn already_placed(&self, relocs: &[Reloc]) -> bool {
        let Some((tail, body)) = self.instructions().split_last() else {
            return false;
        };
        if !tail.is_jmp_near()
            || !relocs.last().is_some_and(|r| continues(r) && usize::from(r.0) + REL32_BYTES == self.code.len())
            || !relocs.is_sorted_by(|a, b| a.0 < b.0)
        {
            return false;
        }
        // Relaxation starts with wide branches. Prove rel8 reach even
        // before any other short branch has shrunk.
        let mut wide_len = self.code.len();
        body.iter().all(|instr| {
            if instr.is_jcc_short() {
                wide_len += REL32_BYTES;
                return wide_len <= i8::MAX as usize && self.local_short(instr, relocs);
            }
            Self::stays_fixed(instr, relocs)
        })
    }

    fn stays_fixed(instr: &Instruction, relocs: &[Reloc]) -> bool {
        if !leaves_row(instr) && !instr.is_invalid() && !instr.is_ip_rel_memory_operand() {
            // The encoder can shorten or reorder prefixes on alignment padding.
            return instr.mnemonic() != Mnemonic::Nop || instr.len() == 1;
        }
        let end = instr.next_ip() - ORIGINAL_BASE;
        instr.is_jcc_near() && relocs
            .binary_search_by_key(&end, |r| u64::from(r.0) + REL32_BYTES as u64)
            .is_ok_and(|i| relocs[i].1 == SUCCESSOR)
    }

    /// Reuse the drained decoder storage for the encoder. Rows without a
    /// continuation keep their built bytes.
    pub(crate) fn reorder(self, relocs: &[Reloc]) -> Option<TableRow> {
        if !relocs.iter().any(continues) || self.already_placed(relocs) {
            return None;
        }
        let Scratch { instructions, holes, address, ops } = self.scratch;
        let mut projection = Projection { fields: std::borrow::Cow::Borrowed(relocs), ops };
        if !relocs.is_sorted_by_key(|r| r.0) {
            projection.fields.to_mut().sort_by_key(|r| r.0);
        }
        operations(self.code, instructions, &mut projection)?;
        let tail = entry_tail(&projection);
        fold_trampolines(&mut projection, tail, holes);
        assemble(&projection, placement(&projection, tail)?, instructions, address, tail)
    }
}

/// A relocation fixes the instruction's bytes. One DeclareByte can hold
/// all 15 bytes of any x86 instruction, keeping one encoder offset per op.
fn fixed(ip: u64, bytes: &[u8]) -> Instruction {
    let mut data = Instruction::with_declare_byte(bytes).expect("one x86 instruction");
    data.set_ip(ip);
    data
}

fn operations(
    code: &[u8],
    decoded: &mut Vec<Instruction>,
    projection: &mut Projection<'_, '_>,
) -> Option<()> {
    projection.ops.clear();
    projection.ops.reserve_exact(decoded.len());
    let fields = projection.fields.as_ref();
    let ops = &mut *projection.ops;
    let mut first = 0;
    for instr in decoded.drain(..) {
        if instr.is_invalid() {
            return None;
        }
        let start = usize::try_from(instr.ip() - ORIGINAL_BASE).ok()?;
        let end = start + instr.len();
        let mut last = first;
        while last < fields.len() && usize::from(fields[last].0) < end {
            last += 1;
        }
        let span = first..last;
        first = last;
        let op = if span.is_empty() {
            Op {
                instr,
                flow: flow_of(&instr)?,
                fields: Fields::Original(span),
            }
        } else {
            let bytes = &code[start..end];
            Op {
                instr: fixed(instr.ip(), bytes),
                flow: hole_flow(bytes),
                fields: Fields::Original(span),
            }
        };
        ops.push(op);
    }
    Some(())
}

/// When NEXT occurs only in guards or their trampolines, keep the
/// entry run's TAKEN jump as the tail. Other runs may have the same
/// successor. The stitcher drops only the physically adjacent jump.
fn entry_tail(projection: &Projection<'_, '_>) -> Tail {
    let ops = &projection.ops;
    for (at, op) in ops.iter().enumerate() {
        if !matches!(op.flow, Flow::Jump(_)) {
            continue;
        }
        if !Tail::Taken.ends(op.flow, projection.relocs(op)) {
            return Tail::Next;
        }
        for [previous, next] in ops[at..].array_windows() {
            if continuation(next.flow, projection.relocs(next))
                && !matches!(previous.flow, Flow::Jump(_))
            {
                return Tail::Next;
            }
        }
        return Tail::Taken;
    }
    Tail::Next
}

/// The hole (index, addend) of a lone jump other than the selected tail.
fn trampoline_hole(
    ops: &[Op],
    at: usize,
    tail: Tail,
    fields: &[Reloc],
) -> Option<(u8, i32)> {
    let op = &ops[at];
    if op.flow != Flow::Jump(None) || at == 0 || !matches!(ops[at - 1].flow, Flow::Jump(_)) {
        return None;
    }
    let reloc = op.fields.slice(fields).first()?;
    (reloc.1 == SUCCESSOR && !tail.targets(reloc)).then_some((reloc.2, reloc.3))
}

/// `op`'s branch, going through `hole` itself.
fn through_hole(op: &Op, (index, addend): (u8, i32)) -> Op {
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
fn fold_trampolines(
    projection: &mut Projection<'_, '_>,
    tail: Tail,
    holes: &mut Vec<Trampoline>,
) {
    let fields = projection.fields.as_ref();
    let ops = &mut *projection.ops;
    holes.clear();
    holes.extend((0..ops.len())
        .filter_map(|at| Some((ops[at].instr.ip(), trampoline_hole(ops, at, tail, fields)?))));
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

/// Keeping the entry and first continuation hot leaves at most two
/// contiguous spans per part. The encoder and relocator share this order.
type Part = std::iter::Chain<Range<usize>, Range<usize>>;

fn placement(projection: &Projection<'_, '_>, tail: Tail) -> Option<[Part; 2]> {
    let ops = &projection.ops;
    if !matches!(ops.last()?.flow, Flow::Jump(_)) {
        return None;
    }
    let mut entry_end = 0;
    let mut start = 0;
    for (at, op) in ops.iter().enumerate() {
        if !matches!(op.flow, Flow::Jump(_)) {
            continue;
        }
        let end = at + 1;
        if tail.ends(op.flow, projection.relocs(op)) {
            let hot = (0..entry_end).chain(start..end);
            let cold = (entry_end..start).chain(end..ops.len());
            return Some([hot, cold]);
        }
        if start == 0 {
            entry_end = end;
        }
        start = end;
    }
    None
}

impl TableRow {
    /// Move existing fields with the instruction. Branches crossing the hot
    /// boundary need a LOCAL relocation because the stitcher separates the parts.
    fn relocate(
        &mut self,
        projection: &Projection<'_, '_>,
        address: &[usize],
        k: usize,
        end: usize,
    ) -> Option<()> {
        let ops = &projection.ops;
        let start = address[k];
        // Original fields use row offsets. Folded jumps own an instruction offset.
        let origin = match ops[k].fields {
            Fields::Original(_) => usize::try_from(ops[k].instr.ip() - ORIGINAL_BASE).ok()?,
            Fields::Folded(_) => 0,
        };
        for &(offset, class, index, addend) in projection.relocs(&ops[k]) {
            let relative = usize::from(offset).checked_sub(origin)?;
            let field = u16::try_from(start + relative).ok()?;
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
    projection: &Projection<'_, '_>,
    parts: [Part; 2],
    instructions: &mut Vec<Instruction>,
    address: &mut Vec<usize>,
    tail: Tail,
) -> Option<TableRow> {
    let ops = &projection.ops;
    let (code, hot_len) = encode_parts(ops, &parts, instructions, address)?;
    let mut layout = TableRow {
        code,
        hot_len,
        relocs: Vec::with_capacity(projection.fields.len()),
    };
    let mut end = layout.code.len();
    for k in parts.into_iter().flatten().rev() {
        layout.relocate(projection, address, k, end)?;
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
#[path = "layout_tests.rs"]
mod tests;
