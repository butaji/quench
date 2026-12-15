//! dispatch_fast: window activations, the staged activation (`step_activation_of`) of a script
//! window shaped by its target (`KeepingWindow`): a keeping entry's window keeps the values passed past
//! its registers, and a rest body's rest register holds the gathered array, or `undefined` for a rest view
//! that keeps the values instead.
#![allow(unused_imports)]
use quench_runtime::staged::Arenas;
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::{ActivationCall, EntersCall, step_activation_of};
use quench_runtime::staged::call_keeping::{KeepingFill, KeepingWindow, keeping_window_words};

/// A window activation of the lane: `target`'s call at `ip` from registers `r`, passed the `argc`
/// values at `passed`, its window `shape` needing `room` value words. The entry reports `entered`
/// values and the register of its first kept value (`kept`). A rest array is made once the window
/// is admitted, so `target` is then a copy the allocation cannot move.
pub(super) struct LaneWindowCall<'a, const GENERAL: bool> {
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &'a ScriptCallTarget,
    passed: *const Value,
    argc: u16,
    this: Value,
    shape: KeepingWindow,
    room: usize,
    entered: u16,
}

impl<'a, const GENERAL: bool> LaneWindowCall<'a, GENERAL> {
    /// A target that keeps every value passed (`CallEntry::Keeps`), called with its window at
    /// `arguments` of `r`.
    pub(super) fn keeping(
        cx: *mut LaneContext,
        (r, ip): (Registers, Ip),
        target: &'a ScriptCallTarget,
        arguments: Register,
        this: Value,
    ) -> Self {
        // SAFETY: `ip` is a record of the running view, whose window of `r` holds its values.
        let (argc, passed) = unsafe {
            (
                ImmediateLayout::argument_count((*ip).imm()),
                r.0.add(arguments.index()).cast_const(),
            )
        };
        let shape = KeepingWindow {
            registers: target.registers,
            params: target.params,
            keeps: true,
            gathers: false,
        };
        let words = keeping_window_words(target.registers, usize::from(argc), true);
        let room = fill_room::<ACTIVATION_FILL_BLOCK>(words).max(usize::from(target.room));
        Self {
            cx,
            r,
            ip,
            target,
            passed,
            argc,
            this,
            shape,
            room,
            entered: argc,
        }
    }

    /// A rest body that keeps nothing (`TARGET_GATHERS_KEEPING` clear): its rest register the
    /// array of the values past its fixed parameters, or for a rest view `undefined`, the values
    /// kept past its registers.
    pub(super) fn gathering(
        cx: *mut LaneContext,
        (r, ip): (Registers, Ip),
        target: &'a ScriptCallTarget,
        (passed, argc): (*const Value, u16),
        this: Value,
    ) -> Self {
        let view = target.forms & TARGET_REST_VIEW != 0;
        let shape = KeepingWindow {
            registers: target.registers,
            params: target.params,
            keeps: view,
            gathers: true,
        };
        let room = usize::from(target.room) + if view { usize::from(argc) } else { 0 };
        let entered = if view { argc } else { argc.min(target.params) };
        Self {
            cx,
            r,
            ip,
            target,
            passed,
            argc,
            this,
            shape,
            room,
            entered,
        }
    }

    /// The rest register's word: the gathered array where the window keeps nothing.
    fn rest(&self) -> Value {
        if self.shape.keeps || !self.shape.gathers {
            return Value::UNDEFINED;
        }
        let fixed = self.target.params - 1;
        // SAFETY: the `argc` values at `passed` outlive the activation's entry.
        let past = unsafe {
            std::slice::from_raw_parts(
                self.passed.add(usize::from(fixed.min(self.argc))),
                usize::from(self.argc.saturating_sub(fixed)),
            )
        };
        unsafe { vm(self.cx) }.rest_parameter_array(past)
    }
}

impl<const GENERAL: bool> ActivationCall<Concrete<Arenas>> for LaneWindowCall<'_, GENERAL> {
    type Entry = Self;
    type Declined = Ip;

    fn bind(&mut self) -> Result<(u16, ()), Result<(Registers, Ip), Ip>> {
        if plain_activation_refused(self.cx, self.ip) {
            return Err(Err(exit(self.cx, LaneExit::At((self.ip) as usize))));
        }
        Ok((self.argc, ()))
    }

    fn room(&mut self, _stage: &mut Concrete<Arenas>, argc: u16) -> [(u64, u64); 2] {
        self.room_in_lane(argc)
    }

    fn no_room(&mut self, argc: u16) -> Ip {
        self.no_room_in_lane(argc)
    }

    fn entry(&mut self) -> &mut Self {
        self
    }
}

impl<const GENERAL: bool> LaneActivation for LaneWindowCall<'_, GENERAL> {
    fn cx(&self) -> *mut LaneContext {
        self.cx
    }

    fn call_ip(&self) -> Ip {
        self.ip
    }

    fn room_words(&self, _argc: u16) -> usize {
        self.room
    }
}

impl<const GENERAL: bool> EntersCall<Concrete<Arenas>> for LaneWindowCall<'_, GENERAL> {
    type Out = (Registers, Ip);
    type Bound = ();
    type Window = KeepingFill<u64>;

    #[inline(always)]
    fn window(&mut self, _stage: &mut Concrete<Arenas>, argc: u16) -> (u64, KeepingFill<u64>) {
        let rest = self.rest().to_bits();
        let registers = unsafe { vm(self.cx) }
            .lane_stack
            .values
            .top()
            .expose_provenance() as u64;
        (
            registers,
            KeepingFill {
                arguments: self.passed.expose_provenance() as u64,
                argc,
                shape: self.shape,
                rest,
            },
        )
    }

    #[inline(always)]
    fn entered(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        registers: u64,
        _bound: (u16, ()),
    ) -> (Registers, Ip) {
        let vm = unsafe { vm(self.cx) };
        let registers = std::ptr::with_exposed_provenance_mut::<Value>(registers as usize);
        let words = keeping_window_words(
            self.shape.registers,
            usize::from(self.argc),
            self.shape.keeps,
        );
        // SAFETY: capacity holds the admitted window and the values it keeps.
        unsafe {
            vm.lane_stack
                .values
                .set_top(registers.add(words + lane_values::CONTEXT))
        };
        let kept = self.shape.keeps.then_some(self.shape.registers);
        let (r, ip, target, this) = (self.r, self.ip, self.target, self.this);
        enter_window_in_lane::<GENERAL, false>(
            self.cx,
            r,
            ip,
            target,
            Registers(registers),
            self.entered,
            this,
            false,
            None,
            kept,
        )
    }
}

/// The keeping activation of a target of the running program that keeps the values it was
/// passed (`CallEntry::Keeps`), called with its window at `arguments` of `r` (`LaneWindowCall::keeping`).
#[inline(always)]
pub(super) fn activate_keeping_window_in_lane<const GENERAL: bool>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    arguments: Register,
    this: Value,
) -> Result<(Registers, Ip), Ip> {
    let call = &mut LaneWindowCall::<GENERAL>::keeping(cx, (r, ip), target, arguments, this);
    step_activation_of(&mut read_stage(cx), call, ())
}
