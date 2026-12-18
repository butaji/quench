//! Escapes of register code: a `reset` opens a mark in its frame (`Enter`), and an `Abort` resumes
//! the innermost mark of the run, discarding the frames above it. The run's loop (`super`) calls
//! `escape` when an instruction or a callee aborts.

use super::{Cursor, read, code_of, frame_in, write};
use crate::residual::regs::Ins;
use crate::repr::word::Boxed;
use crate::residual::exec::{Exit, Flow, Program, State};
use crate::residual::regs::Reg;

/// An open reset (`Enter`): the frame it is in (`func`, `base`), the depth of the frame stack and the
/// stack's height when it opened, where its value goes (`dst`) and where the run resumes (`to`).
#[derive(Clone, Copy)]
pub struct Mark {
    func: u32,
    base: usize,
    depth: usize,
    height: usize,
    to: u32,
    dst: Reg,
}

/// Opens a mark at the current frame: the frame stack's depth and the stack's height are the ones
/// an escape restores.
#[inline]
pub fn open(st: &mut State, cur: &Cursor, to: u32, dst: Reg) {
    st.marks.push(Mark { func: cur.func, base: cur.base, depth: st.frames.len(), height: st.stack.len(), to, dst });
}

/// The escape instructions of the loop: `Enter` opens a mark, `Leave` closes it, and `Abort` leaves
/// the run with its value (an `escape` resumes it at the innermost mark).
#[inline(always)]
pub fn escape_ins(st: &mut State, cur: &Cursor, ins: Ins) -> Result<(), Flow> {
    match ins {
        Ins::Enter { to, dst } => open(st, cur, to, dst),
        Ins::Leave => {
            st.marks.pop();
        }
        Ins::Abort { src } => return Err(Box::new(Exit::Abort(read(&st.stack, cur.base, src)))),
        _ => unreachable!("escape_ins takes an escape"),
    }
    Ok(())
}

/// An abort (`Exit::Abort`) goes to the innermost open mark of this run (those past `marks`): the
/// run resumes there. Any other exit, or an abort with no mark of the run, leaves the run.
pub fn escape<'p>(prog: &'p Program, st: &mut State, cur: &mut Cursor<'p>, marks: usize, flow: Flow) -> Result<(), Flow> {
    let aborted = match &*flow {
        Exit::Abort(v) => Some(*v),
        _ => None,
    };
    match aborted {
        Some(v) if st.marks.len() > marks => {
            resume(prog, st, cur, v);
            Ok(())
        }
        _ => {
            st.marks.truncate(marks);
            Err(flow)
        }
    }
}

/// Resumes the innermost mark's frame with `v` in its destination: the frames and stack above the
/// mark are discarded, the escape's frames with them.
fn resume<'p>(prog: &'p Program, st: &mut State, cur: &mut Cursor<'p>, v: Boxed) {
    let m = st.marks.pop().expect("an escape has an open mark");
    st.frames.truncate(m.depth);
    st.stack.truncate(m.height);
    cur.func = m.func;
    cur.code = code_of(prog, m.func);
    frame_in(st, m.base, cur.code);
    cur.base = m.base;
    cur.pc = m.to as usize;
    write(&mut st.stack, m.base, m.dst, v);
}

