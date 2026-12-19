//! Cold deoptimization unwind stack for dual-entry `u-jit` bodies and direct/recursive calls.

use std::cell::RefCell;

use quench_runtime::Value;

use crate::compiled::LaneExit;
use crate::compiled::exit_protocol::LaneExitOps2;

/// Internal return status between dual-entry `u-jit` `fast_entry` callers and the root wrapper.
/// Never returned past the `BodyEntry` wrapper (distinct from all `LaneStatus` discriminants).
pub const UJIT_UNWIND_DEOPT: u32 = 2;

const U32_SHIFT: u32 = 32;
const U16_SHIFT: u32 = 16;
const U16_MASK: u64 = 0xffff;

/// One materialized guest activation captured during a cold `u-jit` unwind.
pub struct DeoptFrame {
    pub function_id: u32,
    pub pc: u32,
    pub this_bits: u64,
    pub captures_bits: u64,
    pub callee_bits: u64,
    pub regs: Vec<Value>,
    pub inlined_exit: Option<(u32, u32)>,
    pub inlined_scratch: Vec<Value>,
}

thread_local! {
    static UJIT_DEOPT_FRAMES: RefCell<Vec<DeoptFrame>> = const { RefCell::new(Vec::new()) };
}

/// Captures the innermost non-inlined frame at a cold side exit inside `fast_entry`.
///
/// # Safety
/// `regs_ptr` must be valid for reads of `reg_count` `Value`s.
pub unsafe extern "C" fn quench_ujit_push_deopt_frame(
    fn_and_pc: u64,
    this_bits: u64,
    captures_bits: u64,
    regs_ptr: *const Value,
    reg_count: u64,
) -> u64 {
    let function_id = (fn_and_pc >> U32_SHIFT) as u32;
    let pc = fn_and_pc as u32;
    let regs = unsafe { copy_values(regs_ptr, reg_count as usize) };
    UJIT_DEOPT_FRAMES.with(|slot| {
        let mut frames = slot.borrow_mut();
        frames.clear();
        frames.push(DeoptFrame {
            function_id,
            pc,
            this_bits,
            captures_bits,
            callee_bits: 0,
            regs,
            inlined_exit: None,
            inlined_scratch: Vec::new(),
        });
    });
    0
}

/// Captures the innermost frame when a cold side exit fires inside an inlined callee of `fast_entry`.
///
/// # Safety
/// `regs_ptr` and `scratch_ptr` must be valid for reads of the packed root and scratch counts.
pub unsafe extern "C" fn quench_ujit_push_inlined_deopt_frame(
    fn_and_frame: u64,
    inl_pc_and_counts: u64,
    this_bits: u64,
    captures_bits: u64,
    regs_ptr: *const Value,
    scratch_ptr: *const Value,
) -> u64 {
    let function_id = (fn_and_frame >> U32_SHIFT) as u32;
    let inl_frame = fn_and_frame as u32;
    let inl_pc = (inl_pc_and_counts >> U32_SHIFT) as u32;
    let reg_count = ((inl_pc_and_counts >> U16_SHIFT) & U16_MASK) as usize;
    let scratch_len = (inl_pc_and_counts & U16_MASK) as usize;
    let regs = unsafe { copy_values(regs_ptr, reg_count) };
    let inlined_scratch = unsafe { copy_values(scratch_ptr, scratch_len) };
    UJIT_DEOPT_FRAMES.with(|slot| {
        let mut frames = slot.borrow_mut();
        frames.clear();
        frames.push(DeoptFrame {
            function_id,
            pc: inl_pc,
            this_bits,
            captures_bits,
            callee_bits: 0,
            regs,
            inlined_exit: Some((inl_frame, inl_pc)),
            inlined_scratch,
        });
    });
    0
}

/// Records the caller frame during a cold `UJIT_UNWIND_DEOPT` chain and stamps `child_callee_bits`
/// onto the child frame that unwound into it.
///
/// # Safety
/// `regs_ptr` must be valid for reads of `reg_count` `Value`s.
pub unsafe extern "C" fn quench_ujit_attach_caller(
    fn_and_call_pc: u64,
    this_bits: u64,
    captures_bits: u64,
    child_callee_bits: u64,
    regs_ptr: *const Value,
    reg_count: u64,
) -> u64 {
    let function_id = (fn_and_call_pc >> U32_SHIFT) as u32;
    let call_pc = fn_and_call_pc as u32;
    let regs = unsafe { copy_values(regs_ptr, reg_count as usize) };
    UJIT_DEOPT_FRAMES.with(|slot| {
        let mut frames = slot.borrow_mut();
        if let Some(child) = frames.last_mut() {
            child.callee_bits = child_callee_bits;
        }
        frames.push(DeoptFrame {
            function_id,
            pc: call_pc,
            this_bits,
            captures_bits,
            callee_bits: 0,
            regs,
            inlined_exit: None,
            inlined_scratch: Vec::new(),
        });
    });
    0
}

/// Finishes a root `BodyEntry` wrapper unwind by restoring the root frame's registers and returning
/// the `LaneExit` word for the engine. Child frames, if any, stay queued for `take_deopt_frames`.
///
/// # Safety
/// `root_registers` must be writable for at least `caller_registers` `Value`s.
pub unsafe extern "C" fn quench_ujit_finish_root_unwind(
    root_registers: *mut Value,
    caller_registers: u64,
) -> u64 {
    let (root, empty) = UJIT_DEOPT_FRAMES.with(|slot| {
        let mut frames = slot.borrow_mut();
        let root = frames
            .pop()
            .expect("quench_ujit_finish_root_unwind expects a pushed root frame");
        (root, frames.is_empty())
    });
    let count = root.regs.len().min(caller_registers as usize);
    if count > 0 {
        unsafe {
            std::ptr::copy_nonoverlapping(root.regs.as_ptr(), root_registers, count);
        }
    }
    if empty
        && let Some((inl_frame, inl_pc)) = root.inlined_exit
    {
        unsafe {
            copy_into_lane_scratch(&root.inlined_scratch);
        }
        return LaneExit::Inlined { frame: inl_frame as usize, pc: inl_pc }.word();
    }
    LaneExit::At(root.pc as usize).word()
}

/// Takes any queued child deopt frames (stored innermost-first) for `body_exits.rs`.
pub fn take_deopt_frames() -> Option<Vec<DeoptFrame>> {
    UJIT_DEOPT_FRAMES.with(|slot| {
        let mut frames = slot.borrow_mut();
        (!frames.is_empty()).then(|| std::mem::take(&mut *frames))
    })
}

/// Clears queued deopt frames on termination.
pub fn clear_deopt_frames() {
    UJIT_DEOPT_FRAMES.with(|slot| slot.borrow_mut().clear());
}

unsafe fn copy_values(ptr: *const Value, count: usize) -> Vec<Value> {
    if count == 0 || ptr.is_null() {
        return Vec::new();
    }
    unsafe { std::slice::from_raw_parts(ptr, count) }.to_vec()
}

unsafe fn copy_into_lane_scratch(src: &[Value]) {
    if src.is_empty() {
        return;
    }
    let scratch = &mut unsafe { &mut *crate::compiled::lane_body_context::frame_in_lane() }.scratch;
    if scratch.len() < src.len() {
        scratch.resize(src.len(), Value::UNDEFINED);
    }
    scratch[..src.len()].copy_from_slice(src);
}
