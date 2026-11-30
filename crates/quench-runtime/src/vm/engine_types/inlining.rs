//! Inlining: inlined calls, their frames and guards.

use super::*;

/// The callees a site's history holds unspilled: sites stay monomorphic (mandreel: 131K, none
/// polymorphic), so one keeps an entry at 32 bytes instead of 112.
pub const INLINE_SITE_TARGETS: usize = 1;

/// An inlined call. Its registers are the unit's: the caller's are its first, and each
/// callee's start at its `base`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InlinedCall {
    pub recovery: CallRecovery,
    /// The frame whose function makes the call; `None` for the caller's.
    pub parent: Option<usize>,
    /// The PC of the call in its parent's function.
    pub call: u32,
    pub target: CallTarget,
    /// The register holding the callee, guarded at the call.
    pub callee_register: Register,
    /// An OSR region's entry word holding the callee, which the region resolved at compile
    /// time and dropped the caller's read for; the marker reads it there instead of the
    /// register, which the loop may reuse.
    pub callee_entry_word: Option<u32>,
    /// The register holding the call's receiver, the callee's `this`.
    pub receiver: Register,
    /// The call's first argument register.
    pub window: Register,
    pub arguments: u16,
    /// The register the call's completion writes in its parent, dead until then; `None` for a returning call.
    pub result: Option<Register>,
    /// The callee's register 0.
    pub base: Register,
    pub registers: u16,
    /// The unit PC of the call's next alternative's marker, where a callee other than this
    /// frame's goes; `None` for the last, which leaves at the call.
    pub alternative: Option<usize>,
    /// For a call through a forwarding native (`CalleeBinding::Forwarded`), the register
    /// holding the native and its identity, which the call guards too; the callee register
    /// then holds the function it calls, the receiver is the first argument and the window
    /// the rest (`Planner::through_call`).
    pub function_call: Option<(Register, Value)>,
}

/// An inlining region's PCs and frames. Its instructions take consecutive PCs from the
/// header, then each jump out of the region takes one past them (`Origin::Leave`).
pub struct Inlining {
    /// By offset from the header.
    pub origins: Vec<Origin>,
    pub frames: Vec<InlineFrame>,
    /// The captures inlined callees read, by the frame and its depth-0 slot: a callee's
    /// `LoadCapture` reads `CALLEE_CAPTURE` with its index here, which the entry resolves
    /// in the callee's own environment (`loop_entry_in_lane`).
    pub callee_captures: Vec<(usize, u16)>,
    /// The caller's register count: every register from it on is an inlined callee's.
    pub caller_registers: u16,
    /// The caller's backward jump PC: the last caller PC of the loop it closes.
    pub latch: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct InlineFrame {
    /// The caller's PC of the call.
    pub call: u32,
    /// The function inlined; `guard` verifies its current field or capture at entry.
    pub callee: Value,
    /// The callee's function id.
    pub function: u32,
    /// The caller register the call read the callee from.
    pub callee_register: Register,
    /// The call's first argument register and count.
    pub window: Register,
    pub arguments: u16,
    /// The caller register the call's result lands in.
    pub result: Register,
    pub guard: InlineGuard,
    /// The caller register holding the call's receiver, which the region never writes.
    pub receiver: Register,
    /// The callee's register 0 in the region.
    pub base: Register,
    pub registers: u16,
    /// The callee's parameters bound to caller registers, which hold its values for them.
    pub bound: [Option<Register>; MAX_INLINE_PARAMS],
}

/// A call an inlining region runs in place (`inline_region`): the callee's instructions in
/// the caller's region, its registers above the caller's from `base`, its numeric
/// parameters the call's arguments and the others the caller registers they were moved
/// from, its receiver the caller's.
#[derive(Clone, Copy, Debug)]
pub enum InlineGuard {
    Field(usize),
    /// The callee's read at this region offset, kept in the region because its receiver
    /// changes in the loop: native code compares its value with the callee right after it,
    /// leaving before the read where it differs.
    AtRead,
    /// A depth-zero plain capture, checked by the VM at every native entry.
    Capture(u16),
    /// A caller register the loop never writes, live at its header (`const f = …; for (…) f(…)`),
    /// checked by the VM at every native entry.
    Register(Register),
}

/// The parameters an inlined callee may have, each bound or numeric (`InlineFrame::bound`).
pub const MAX_INLINE_PARAMS: usize = 8;

/// The words a VM frame's register file keeps spare past its environment window for the windows of the
/// callees a loop region inlines (`base_region::function::inline_base`), which start past that window:
/// the stitch policy's window and the context words around it.
pub const INLINED_WINDOW_ROOM: usize = 64;
