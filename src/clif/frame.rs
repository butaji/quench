//! Frame elision, the printer's last step. Cranelift gives every x86-64 function a frame
//! (`push rbp; mov rbp, rsp` on entry, `mov rsp, rbp; pop rbp` before each exit), also one that
//! keeps nothing on the stack. A handler that makes no call and has no frame contents (no
//! spills, slots or saved registers) runs without it: its entry is past the frame setup, and each
//! exit instruction moves over its frame restore. The code keeps its length, so its branches and
//! relocations stay where they are but those inside a moved exit.

use cranelift_codegen::ir::Function;
use cranelift_codegen::CompiledCode;
use cranelift_module::ModuleReloc;

/// The frame setup Cranelift starts a function with, and the restore before each exit.
const SETUP: [u8; 4] = [0x55, 0x48, 0x89, 0xe5];
const RESTORE: [u8; 4] = [0x48, 0x89, 0xec, 0x5d];
/// A four-byte nop: the setup's bytes when a direct jump enters the function at its start.
const NOP4: [u8; 4] = [0x0f, 0x1f, 0x40, 0x00];
/// Fills the bytes an exit moved out of: never run.
const INT3: u8 = 0xcc;

/// The bytes of the exit instruction at the start of `code`: `ret`, `jmp rel32` or `jmp reg`.
fn exit_len(code: &[u8]) -> Option<usize> {
    let jmp_reg = |modrm: u8| modrm & 0xf8 == 0xe0;
    match code {
        [0xc3, ..] => Some(1),
        [0xe9, ..] => Some(5),
        [0xff, m, ..] if jmp_reg(*m) => Some(2),
        [0x41, 0xff, m, ..] if jmp_reg(*m) => Some(3),
        _ => None,
    }
}

/// Whether `func` makes a call that returns to it (a frame holds its return address aligned).
fn calls(func: &Function) -> bool {
    let insts = func.layout.blocks().flat_map(|b| func.layout.block_insts(b));
    insts.map(|i| func.dfg.insts[i].opcode()).any(|op| op.is_call() && !op.is_return())
}

fn exits(func: &Function) -> usize {
    let insts = func.layout.blocks().flat_map(|b| func.layout.block_insts(b));
    insts.filter(|&i| func.dfg.insts[i].opcode().is_return()).count()
}

/// The code of `func` without its frame and the offset its entry is at, when it needs none.
pub fn elide(func: &Function, code: &CompiledCode, relocs: &mut [ModuleReloc]) -> Option<(Vec<u8>, u32)> {
    let frame = code.buffer.frame_layout()?;
    let bytes = code.code_buffer();
    if frame.frame_to_fp_offset != 0 || calls(func) || !bytes.starts_with(&SETUP) {
        return None;
    }
    let at: Vec<(usize, usize)> = (0..bytes.len()).filter(|&i| bytes[i..].starts_with(&RESTORE)).filter_map(|i| Some((i, exit_len(&bytes[i + RESTORE.len()..])?))).collect();
    if at.len() != exits(func) {
        return None;
    }
    let mut out = bytes.to_vec();
    out[..SETUP.len()].copy_from_slice(&NOP4);
    for &(i, n) in &at {
        let exit = i + RESTORE.len();
        out.copy_within(exit..exit + n, i);
        out[i + n..exit + n].fill(INT3);
        relocs.iter_mut().filter(|r| (exit..exit + n).contains(&(r.offset as usize))).for_each(|r| r.offset -= RESTORE.len() as u32);
    }
    Some((out, SETUP.len() as u32))
}
