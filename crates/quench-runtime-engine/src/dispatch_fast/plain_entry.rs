//! dispatch_fast: plain window entry and activation, as staged steps.
#![allow(unused_imports)]
use quench_runtime::staged::Arenas;
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::{
    ActivationCall, EntersCall, PlainWindow, concrete_admits_activation, step_entry_of,
};

/// A plain window's entry in the lane (`staged::call_activation::step_entry_of`): the admitted call at
/// `ip` of `target` from registers `r`, passed the values at `passed` (at most its parameters), with
/// receiver `this`. `GENERAL` and `SETTLES` are `enter_window_of_in_lane`'s.
pub(super) struct LanePlainEntry<'a, const GENERAL: bool, const SETTLES: bool> {
    pub(super) cx: *mut LaneContext,
    pub(super) r: Registers,
    pub(super) ip: Ip,
    pub(super) target: &'a ScriptCallTarget,
    pub(super) passed: *const Value,
    pub(super) this: Value,
    pub(super) constructs: bool,
}

impl<'a, const GENERAL: bool, const SETTLES: bool> LanePlainEntry<'a, GENERAL, SETTLES> {
    pub(super) fn new(
        cx: *mut LaneContext,
        (r, ip): (Registers, Ip),
        target: &'a ScriptCallTarget,
        passed: *const Value,
        (this, constructs): (Value, bool),
    ) -> Self {
        Self {
            cx,
            r,
            ip,
            target,
            passed,
            this,
            constructs,
        }
    }

    /// The staged entry (`step_entry_of`) of the `argc` passed values.
    pub(super) fn enter(mut self, argc: u16) -> (Registers, Ip) {
        step_entry_of(&mut read_stage(self.cx), &mut self, (argc, ()))
    }
}

impl<const GENERAL: bool, const SETTLES: bool> EntersCall<Concrete<Arenas>>
    for LanePlainEntry<'_, GENERAL, SETTLES>
{
    type Out = (Registers, Ip);
    type Bound = ();
    type Window = PlainWindow<u64>;

    #[inline(always)]
    fn window(&mut self, _stage: &mut Concrete<Arenas>, argc: u16) -> (u64, PlainWindow<u64>) {
        // Only `script_call_settles_miss` activates a settling target, and it says so statically,
        // so the other call forms decide the completion without reading the target's entry.
        debug_assert_eq!(
            SETTLES,
            self.target.settles(),
            "a settling target activates through its own call form"
        );
        let arguments = self.passed.expose_provenance() as u64;
        let registers = unsafe { vm(self.cx) }
            .lane_stack
            .values
            .top()
            .expose_provenance() as u64;
        (
            registers,
            PlainWindow {
                arguments,
                count: argc,
                live: u16::from(self.target.fill).max(argc),
            },
        )
    }

    #[inline(always)]
    fn entered(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        registers: u64,
        (argc, ()): (u16, ()),
    ) -> (Registers, Ip) {
        let vm = unsafe { vm(self.cx) };
        let target = self.target;
        let registers = std::ptr::with_exposed_provenance_mut::<Value>(registers as usize);
        // SAFETY: capacity holds the window's admitted room (`ScriptCallTarget::room`).
        unsafe {
            vm.lane_stack
                .values
                .set_top(registers.add(usize::from(target.registers) + lane_values::CONTEXT))
        };
        let (r, ip, this, constructs) = (self.r, self.ip, self.this, self.constructs);
        enter_window_of_in_lane::<GENERAL, SETTLES, true>(
            self.cx,
            vm,
            r,
            ip,
            target,
            Registers(registers),
            argc,
            this,
            constructs,
            None,
            None,
        )
    }
}

/// A plain activation of the lane (`staged::call_activation::step_activation_of`): `entry`'s call,
/// its values from register `arguments` on. A call passing more values than the target keeps as
/// parameters takes the keeping form.
pub(super) struct LanePlainActivation<'a> {
    pub(super) entry: LanePlainEntry<'a, true, false>,
    pub(super) arguments: Register,
}

impl<'a> LanePlainActivation<'a> {
    pub(super) fn new(
        cx: *mut LaneContext,
        r: Registers,
        ip: Ip,
        target: &'a ScriptCallTarget,
        arguments: Register,
        (this, constructs): (Value, bool),
    ) -> Self {
        // SAFETY: the call's window of `r` holds its values.
        let passed = unsafe { r.0.add(arguments.index()).cast_const() };
        Self {
            entry: LanePlainEntry::new(cx, (r, ip), target, passed, (this, constructs)),
            arguments,
        }
    }
}

impl<'a> ActivationCall<Concrete<Arenas>> for LanePlainActivation<'a> {
    type Entry = LanePlainEntry<'a, true, false>;
    type Declined = Ip;

    fn bind(&mut self) -> Result<(u16, ()), Result<(Registers, Ip), Ip>> {
        let LanePlainEntry {
            cx,
            r,
            ip,
            target,
            this,
            constructs,
            ..
        } = self.entry;
        // SAFETY: `ip` is a record of the running view.
        let argc = ImmediateLayout::argument_count(unsafe { (*ip).imm() });
        if plain_activation_refused(cx, ip) {
            return Err(Err(exit(cx, LaneExit::At((ip) as usize))));
        }
        if keeps_passed_values(target, argc) {
            return Err(keeping_form_entry_in_lane(
                cx,
                r,
                ip,
                target,
                self.arguments,
                this,
                constructs,
            ));
        }
        Ok((argc.min(target.params), ()))
    }

    fn room(&mut self, _stage: &mut Concrete<Arenas>, argc: u16) -> [(u64, u64); 2] {
        self.room_in_lane(argc)
    }

    fn no_room(&mut self, argc: u16) -> Ip {
        self.no_room_in_lane(argc)
    }

    fn entry(&mut self) -> &mut Self::Entry {
        &mut self.entry
    }
}

impl LaneActivation for LanePlainActivation<'_> {
    fn cx(&self) -> *mut LaneContext {
        self.entry.cx
    }

    fn call_ip(&self) -> Ip {
        self.entry.ip
    }

    fn room_words(&self, _argc: u16) -> usize {
        usize::from(self.entry.target.room)
    }
}

/// An activation of the lane: its call record, and the value words its window needs for `argc` kept
/// values. `room` and `no_room` of `ActivationCall` are these defaults, which every lane activation
/// shares (`lane_room`, `script_call_frame_in_lane`).
pub(super) trait LaneActivation {
    /// The lane context the call runs in.
    fn cx(&self) -> *mut LaneContext;
    /// The call record the activation runs from.
    fn call_ip(&self) -> Ip;
    /// The value words the window needs for `argc` kept values.
    fn room_words(&self, argc: u16) -> usize;
    /// The admission words for `argc` kept values (`lane_room`).
    fn room_in_lane(&self, argc: u16) -> [(u64, u64); 2] {
        lane_room(unsafe { vm(self.cx()) }, self.room_words(argc))
    }
    /// The frame a call without room on the lane stack grows into (`script_call_frame_in_lane`).
    fn no_room_in_lane(&self, argc: u16) -> Ip {
        script_call_frame_in_lane(self.call_ip(), self.room_words(argc))
    }
}

/// The admission words of an activation needing `needed` value words (`call_activation::admit_activation`):
/// the records and their limit, then the values' room and the need.
pub(super) fn lane_room(vm: &Vm, needed: usize) -> [(u64, u64); 2] {
    let stack = &vm.lane_stack;
    [
        (
            stack.activation_count() as u64,
            stack.activation_limit.get() as u64,
        ),
        (stack.values.room() as u64, needed as u64),
    ]
}

/// Whether the lane refuses the plain activation of the call record `ip`: a call that returns its callee's
/// completion completes its caller too, which only an activation's return does in the lane (a host permitting
/// proper tail calls sends strict terminal calls to the general dispatch path).
#[inline]
pub(super) fn plain_activation_refused(cx: *mut LaneContext, ip: Ip) -> bool {
    // SAFETY: `ip` is a record of the running view.
    let returns = unsafe { (*ip).returns_from_frame() };
    returns && !returning_call_admitted(cx)
}

/// Whether a call of `target` passed `argc` values keeps the values past its parameters: those stay observable
/// (legacy `f.arguments`, a frame made of the activation), so the keeping activation holds them after the
/// registers. A callee no legacy reflection observes is passed its parameters alone, as its frame would keep them.
#[inline]
fn keeps_passed_values(target: &ScriptCallTarget, argc: u16) -> bool {
    argc > target.params && (!target.drops_extra_arguments() || target.forwards())
}

/// `activate_in_lane`'s keeping form, for a call passed more values than its target keeps as parameters: a call
/// keeping every value it was passed, a rest body's array aside, takes the plain push with the values after
/// its registers.
#[cold]
#[inline(never)]
fn keeping_form_entry_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    arguments: quench_runtime::bytecode::Register,
    this: Value,
    constructs: bool,
) -> Result<(Registers, Ip), Ip> {
    if !constructs && target.entry != CallEntry::Gathers {
        return activate_keeping_window_in_lane::<true>(cx, r, ip, target, arguments, this);
    }
    activate_keeping_in_lane::<true>(
        cx,
        r,
        ip,
        target,
        ActivationArguments::Window(arguments),
        this,
        constructs,
        None,
    )
}

/// Whether the lane stack admits an activation needing `needed` value words (`lane_room`).
#[inline(always)]
pub(super) fn admits_room_in_lane(vm: &Vm, needed: usize) -> bool {
    concrete_admits_activation(lane_room(vm, needed))
}
