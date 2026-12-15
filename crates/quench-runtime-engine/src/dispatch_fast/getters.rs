//! Reads that meet an accessor: answered without an activation where the getter's call runs
//! no guest code. The answers and activations are `AccessorCall`'s (`accessor_protocol.rs`).
use quench_runtime::staged::Arenas;
use super::lane_frame::LaneControl;
use super::*;
use quench_runtime::staged::call_getter::{
    GetterAnswer, GetterCall, GetterKind, step_getter_answer_of, step_getter_call_of,
    step_getter_invoke_of,
};
use quench_runtime::staged::{Concrete, Step};
use quench_runtime::vm::accessor_cache::GetterEntryRead;
#[path = "getters/forward.rs"]
mod forward;
use forward::memoize_getter;

/// The lane's primitives of a getter's answer without its call (`call_getter::step_getter_answer_of`),
/// memoized at the field cache site `memo` names.
#[derive(Clone, Copy)]
pub(crate) struct LaneGetterAnswer<'a> {
    pub(crate) cx: *mut LaneContext,
    pub(crate) memo: GetterMemo<'a>,
}

/// Where a lane getter's answer is memoized: nowhere, a site operand, or a read record's site
/// unless the read is nested (read only where an answer is memoized).
#[derive(Clone, Copy)]
pub(crate) enum GetterMemo<'a> {
    Off,
    Site(u16),
    Read(&'a LaneInstruction),
}

impl GetterAnswer<Concrete<Arenas>> for LaneGetterAnswer<'_> {
    type Target = ScriptCallTarget;
    type Value = Value;

    #[inline(always)]
    fn kind(&mut self, _: &mut Concrete<Arenas>, getter: Value) -> GetterKind {
        match unsafe { vm(self.cx) }.function_record(getter).map(FunctionRecord::kind) {
            Some(FunctionKind::Native(_)) => GetterKind::Native,
            _ => GetterKind::Script,
        }
    }

    #[inline(always)]
    fn target(&mut self, _: &mut Concrete<Arenas>, getter: Value) -> Option<ScriptCallTarget> {
        script_target_in_lane(self.cx, getter)
    }

    #[inline(always)]
    fn pure_native(&mut self, _: &mut Concrete<Arenas>, getter: Value, base: Value) -> Option<Value> {
        unsafe { vm(self.cx) }.pure_native_getter_value(getter, base)
    }

    /// Where a read answers the call (`CallEntry::answered_by_read`).
    #[inline(always)]
    fn read_answer(
        &mut self,
        _: &mut Concrete<Arenas>,
        target: &ScriptCallTarget,
        base: Value,
    ) -> Option<Value> {
        let cx = self.cx;
        if target.entry == CallEntry::Reads {
            // A getter only the general path has called has not run its read in the lane yet: it
            // takes the kind its first run would.
            // SAFETY: as `call_read_in_lane`; the context's program outlives the lane run.
            let (entry, code) = unsafe { ((*target.view).records(), &*(*cx).code) };
            if unsafe { record_kind(entry, entry) } == lane_row!(row_returning_field_first::<NOT_LEAF>; NOT_LEAF).kind() {
                // SAFETY: `entry` is the target view's first record, which holds itself.
                unsafe {
                    requicken_at(
                        entry,
                        entry,
                        returning_field_first_kind::<NOT_LEAF>(vm(cx), code, &*entry),
                        crate::dispatch_fast::rewrite::UNCONDITIONAL,
                    )
                };
            }
        // SAFETY: a cached target of the running program.
        } else if let Some(value) = unsafe { constant_body_value(target) } {
            // `return k`: no receiver to bind, nothing to read.
            return Some(value);
        } else if !target.entry.answered_by_read() {
            return None;
        }
        let this = direct_call_this_in_lane(unsafe { vm(cx) }, target, base)?;
        // SAFETY: the running lane's context, a frameless target of its program.
        unsafe { call_read_in_lane(cx, target, ReadArguments::NONE, this) }
    }

    /// Memoizes at the site's accessor entry the forward that proves `base` what the getter
    /// returns for receivers of its layout (`Vm::memoize_getter_answer`, `getter_forward`); a
    /// capture read (`() => binding`) has none.
    #[inline(always)]
    fn memoize(&mut self, _: &mut Concrete<Arenas>, target: &ScriptCallTarget, getter: Value, base: Value) {
        let site = match self.memo {
            _ if target.entry == CallEntry::ReadsCapture => return,
            GetterMemo::Site(site) => site,
            GetterMemo::Read(i) if i.b != quench_runtime::bytecode::FieldBase::NESTED => i.c,
            _ => return,
        };
        memoize_getter(unsafe { vm(self.cx) }, site, getter, base);
    }
}

/// The constant the body of `target` returns where it is `LoadConst` and `Return` of it
/// (`specialize_constant_returns`'s `return_constant_miss` row, a plain leaf's form included):
/// a call of it is that constant, whatever its receiver and arguments.
///
/// # Safety
/// `target` is a cached target of the running program.
#[inline(always)]
unsafe fn constant_body_value(target: &ScriptCallTarget) -> Option<Value> {
    if !target.entry.activates() {
        return None;
    }
    // SAFETY: the program store keeps a derived view alive with its program; its first
    // record is the body's first instruction.
    let records = unsafe { (*target.view).records() };
    let first = unsafe { &*records };
    let kind = unsafe { record_kind(records, records) };
    let constant = kind
        == return_row!(
            quench_runtime::bytecode::RETURN_ROW,
            returning_code(CONSTANT_KIND, NOT_LEAF)
        )
        .kind()
        || kind
            == return_row!(
                quench_runtime::bytecode::RETURN_ROW,
                returning_code(CONSTANT_KIND, PLAIN_LEAF)
            )
            .kind();
    constant.then(|| first.constant())
}

/// The lane's primitives of a getter's call for the read record `i` at `ip` (`step_getter_call_of`).
pub(crate) struct LaneGetter<'a> {
    answer: LaneGetterAnswer<'a>,
    r: Registers,
    ip: Ip,
    i: &'a LaneInstruction,
}

impl<'a> LaneGetter<'a> {
    /// The getter call of the record `i` at `ip`, its answer memoized at `memo`.
    pub(crate) fn new(
        cx: *mut LaneContext,
        (r, ip): (Registers, Ip),
        i: &'a LaneInstruction,
        memo: GetterMemo<'a>,
    ) -> Self {
        Self {
            answer: LaneGetterAnswer { cx, memo },
            r,
            ip,
            i,
        }
    }
}

impl<'a> GetterCall<Concrete<Arenas>> for LaneGetter<'a> {
    type Answer = LaneGetterAnswer<'a>;
    type Out = Result<(Registers, Ip), Ip>;
    #[inline]
    fn answers(&mut self) -> &mut LaneGetterAnswer<'a> {
        &mut self.answer
    }

    /// The registers are the context's again: the answer's read may have made the activations frames.
    #[inline(always)]
    fn answer(&mut self, _: &mut Concrete<Arenas>, value: Value) -> Self::Out {
        let r = unsafe { (*self.answer.cx).registers };
        r.set(Register::from_raw(self.i.a), value);
        Ok((r, following(self.ip)))
    }

    #[inline(always)]
    fn call_native(&mut self, _: &mut Concrete<Arenas>, getter: Value, base: Value) -> Self::Out {
        call_native_getter(self.answer.cx, self.ip, self.i, getter, base)
    }

    #[inline(always)]
    fn call(
        &mut self,
        _: &mut Concrete<Arenas>,
        getter: Value,
        base: Value,
        target: Option<ScriptCallTarget>,
    ) -> Self::Out {
        activate_getter_in_lane(self.answer.cx, self.r, self.ip, getter, base, target)
    }
}

/// A lane read of `base` at the record `i` (at `ip`) that met `getter`: the staged getter call
/// (`call_getter::step_getter_call_of`). Only a read that writes its register is answered in
/// place: a returning read (`RETURN_REGISTER`) completes its activation, which only the getter's
/// activation does. `Err` after a native call that raised leaves the error in `Vm::lane_raised`.
/// A nested read's answer is not memoized.
pub(crate) fn lane_read_getter(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    getter: Value,
    base: Value,
) -> Result<(Registers, Ip), Ip> {
    let writes = !i.returns_from_frame();
    let mut call = LaneGetter::new(cx, (r, ip), i, GetterMemo::Read(i));
    step_getter_call_of(
        &mut read_stage(cx),
        &mut call,
        getter,
        base,
        writes,
    )
}

/// `LaneGetter::call_native`: the native getter called as a lane `Call` of it with no arguments;
/// out of line, so script getters keep their code.
#[cold]
#[inline(never)]
fn call_native_getter(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    getter: Value,
    base: Value,
) -> Result<(Registers, Ip), Ip> {
    let Some(FunctionKind::Native(native)) =
        unsafe { vm(cx) }.function_record(getter).map(FunctionRecord::kind)
    else {
        unreachable!("`kind` named the getter native");
    };
    match native_complete_in_lane(
        cx,
        ip,
        i,
        call_native_in_lane(cx, ip, native, getter, base, &[]),
    ) {
        Resumed::At(r, next, _) => Ok((r, next)),
        Resumed::Exit(next) => Err(next),
    }
}

/// What a getter site's `GetField` record does after one walk of its site's accessor entries
/// (`lane_getter_step`).
pub(crate) enum GetterStep {
    /// A trivial getter's forward (`Vm::getter_entry_read`): the read's value, no call.
    Answer(Value),
    /// The getter's read or call (`lane_read_getter`), found without the fact table's probe
    /// and the second walk `getter_activation_in_lane` makes.
    Read(Result<(Registers, Ip), Ip>),
    /// No entry proves the base: `getter_activation_in_lane`'s lookups decide.
    Miss,
}

/// The getter step for a `GetField` record `i` (at `ip`) of a register or
/// `this`: the entry of the base's layout gives the forward, which only a read that writes its
/// register takes in place (a returning read completes its activation, which only the call
/// does), or the getter, which a lane allowed script calls reads or calls as
/// `getter_activation_in_lane` would. A nested read, and any base no entry proves, is `Miss`.
#[inline(always)]
pub(crate) fn lane_getter_step(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> GetterStep {
    if i.b == quench_runtime::bytecode::FieldBase::NESTED {
        return GetterStep::Miss;
    }
    // SAFETY: the running lane's context and registers.
    let Some(base) =
        (unsafe { field_base_in_lane(cx, r, quench_runtime::bytecode::FieldBase(i.b)) })
    else {
        return GetterStep::Miss;
    };
    let vm = unsafe { vm(cx) };
    let reads = !i.returns_from_frame();
    match vm.getter_entry_read(base, vm.field_cache_index(i.c)) {
        GetterEntryRead::Answer(value, _) if reads => GetterStep::Answer(value),
        // `getter_activation_in_lane` declines a lane without script calls before any lookup.
        GetterEntryRead::Answer(_, getter) | GetterEntryRead::Call(getter)
            if unsafe { hosts_script_calls_in_lane(cx) } =>
        {
            GetterStep::Read(lane_read_getter(cx, r, ip, i, getter, base))
        }
        _ => GetterStep::Miss,
    }
}

/// A script getter's call through the one call row (`step_getter_invoke_of`, getters-as-calls.md) over
/// the read's frame (`lane_frame::getter_frame`): `target` the read resolved, `base` bound as any call's
/// receiver. `None`, which changes nothing, for a call that is not plain: the kept activation takes it.
#[inline(always)]
pub(crate) fn invoke_getter(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    base: Value,
) -> Option<(Registers, Ip)> {
    let function = u16::try_from(target.function).ok()?;
    let mut frame = super::lane_frame::getter_frame(cx, r, ip, target, base, getter_activation);
    // SAFETY: `ip` is the read record of the running view.
    let result = unsafe { (*ip).a };
    match step_getter_invoke_of(
        &mut read_stage(cx),
        &mut frame,
        (),
        function,
        result,
    ) {
        Step::Control(LaneControl::Resumed(Resumed::At(registers, next, _))) => {
            Some((registers, next))
        }
        _ => None,
    }
}

/// The getter's hand-off past the frame's admission (`CallActivation`): a receiver-binding leaf runs as a
/// leaf (`leaf_getter`), else the plain header is pushed at `depth` with no values. Its entry is counted.
///
/// # Safety
/// As `plain_call_activation`, `record` the read record at `ip`.
#[inline(always)]
unsafe fn getter_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    _record: *const LaneInstruction,
    target: *const ScriptCallTarget,
    depth: usize,
    this: Value,
) -> Resumed {
    let (vm, target) = unsafe { (vm(cx), &*target) };
    vm.programs
        .record_js_jit_lane_entry(target.program(), target.function);
    if leaf_binds_this(target.entry.leaf_form())
        && let Some((registers, base)) = unsafe { leaf_getter(cx, r, ip, target, this) }
    {
        return Resumed::At(registers, base, Carried::script(cx));
    }
    plain_getter_activation(cx, vm, r, ip, target, depth, this)
}

/// The plain header of the getter `target` pushed at `depth` (`getter_activation`), with no values:
/// every parameter `undefined` (a dangling, aligned pointer, never read for a count of 0).
#[inline]
fn plain_getter_activation(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    depth: usize,
    this: Value,
) -> Resumed {
    let none: &[Value] = &[];
    let callee_registers = fill_window_in_lane(vm, target, none.as_ptr(), 0);
    let (registers, base) = enter_plain_window(
        cx,
        vm,
        r,
        ip,
        target,
        callee_registers,
        depth,
        0,
        this,
        false,
    );
    Resumed::At(registers, base, Carried::script(cx))
}

/// A receiver-binding leaf getter `target` (`THIS_LEAF`, `CONTEXT_LEAF`) run as a leaf call with no
/// values, the read record at `ip` its call: its return writes the record's `a` and resumes at
/// `following(ip)`, as the plain return does (the other forms rebind `this` from the record's `c`, a
/// `GetField`'s site). `None` where the cache does not hold the target's entry in place (the leaf names
/// its cache entry, which must stay put while it runs).
///
/// # Safety
/// `cx` is the running lane's context, with no leaf running; `target` passed the frame's plain
/// admission (running program, no `with` scope, room by `plain_room`); `this` is its binding.
#[inline(always)]
unsafe fn leaf_getter(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    this: Value,
) -> Option<(Registers, Ip)> {
    let vm = unsafe { vm(cx) };
    debug_assert!(
        unsafe { (*cx).leaf.call }.is_null(),
        "a getter's read materializes a running leaf first"
    );
    let form = target.entry.leaf_form();
    // SAFETY: as `Vm::script_call_entry`; read in place before anything touches the cache, and
    // nothing in the leaf resolves a target or collects.
    let entry = unsafe { &*vm.script_call_entry(target.callee)? };
    if entry.entry != target.entry
        || entry.function != target.function
        || !std::ptr::eq(entry.view, target.view)
    {
        return None;
    }
    Some(unsafe { enter_getter_leaf(cx, vm, r, ip, entry, form, this) })
}

/// `leaf_getter`'s leaf call of the cached `entry` in the window at the top of the lane's stack, the
/// read record at `ip` its call.
///
/// # Safety
/// As `leaf_getter`'s: `plain_room` proved the admitted room, which the stack's length covers only once
/// the leaf is materialized; no collection runs before.
#[inline]
unsafe fn enter_getter_leaf(
    cx: *mut LaneContext,
    vm: &mut Vm,
    r: Registers,
    ip: Ip,
    entry: &ScriptCallTarget,
    form: LeafForm,
    this: Value,
) -> (Registers, Ip) {
    unsafe {
        let window = Registers(vm.lane_stack.values.top());
        lane_enter_leaf(
            cx,
            AdmittedWindow::of(entry, std::ptr::null(), 0),
            window,
            LeafEntryArgs {
                call: ip,
                caller: r,
                target: entry,
                form,
                argc: 0,
                this,
                caller_program: None,
                checked: false,
            },
        )
    }
}

/// The getter read of `row_get_field_getter_refresh` at `ip`: its answer written to `i.a`, the record after it
/// continuing. `None` after the record requickens to the getter-miss form, which `get_field_getter_miss` takes.
fn getter_refresh_resumed(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> Option<Resumed> {
    let base = unsafe { field_base_in_lane(cx, r, quench_runtime::bytecode::FieldBase(i.b)) };
    let accessor = AccessorCall::of(cx);
    let held = base.and_then(|base| {
        let (site, getter) = unsafe { accessor.site_getter(i, base) }?;
        let mut answer = LaneGetterAnswer { cx, memo: GetterMemo::Off };
        let value = step_getter_answer_of(&mut read_stage(cx), &mut answer, getter, base)?;
        accessor.hold_field_hint(ip, i, site, getter, base);
        Some(value)
    });
    let Some(value) = held else {
        requicken(cx, ip, protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_GETTER as u16 }>(), crate::dispatch_fast::rewrite::Why::WIDEN);
        return None;
    };
    r.set(Register::from_raw(i.a), value);
    Some(Resumed::At(r, following(ip), Carried::script(cx)))
}

miss_projection! { @script
    /// The generated getter read (`GETTER_THIS`, `GETTER_REGISTER`) past its hint: the read the
    /// getter's answer makes (`step_getter_answer_of`), whose getter's own field becomes the
    /// hint (`AccessorCall::hold_field_hint`). A getter the answer declines takes `get_field_getter_miss`.
    #[inline(never)]
    pub(crate) fn row_get_field_getter_refresh<>(cx, r, ip, i, view) {
        let base = unsafe { field_base_in_lane(cx, r, quench_runtime::bytecode::FieldBase(i.b)) };
        let accessor = AccessorCall::of(cx);
        let held = base.and_then(|base| {
            let (site, getter) = unsafe { accessor.site_getter(i, base) }?;
            let mut answer = LaneGetterAnswer { cx, memo: GetterMemo::Off };
            let value = step_getter_answer_of(&mut Concrete::new(std::ptr::null()), &mut answer, getter, base)?;
            accessor.hold_field_hint(ip, i, site, getter, base);
            Some(value)
        });
        let Some(value) = held else {
            requicken(cx, ip, protocol_handler::<{ quench_runtime::bytecode::FIELD_READ as u16 }, ACC_NONE, { protocol_family::ELEMENT | protocol_misses::element::GET_FIELD_GETTER as u16 }>());
            sibling!(get_field_getter_miss, r, ip, Carried::script(cx))
        };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script(cx))
    }
}

/// Makes the own field `slot` of `base`, which the record's getter returns, the hint of the
/// `GetField` record at `ip`, in place of the one it holds; whether the record holds it.
pub(crate) fn set_getter_hint(cx: *mut LaneContext, vm: &mut Vm, ip: Ip, site: usize, atom: Atom, base: Value, slot: u16) -> bool {
    if holds_loop_site(ip) {
        return false;
    }
    // SAFETY: `ip` is a `GetField` record of a live view.
    let i = unsafe { &*ip };
    let owned = (unsafe { i.operand.field.shape } == GETTER_HINT).then(|| i.call_link.get());
    let Some(rests) = vm.accessor_rests(base, atom, site) else {
        return false;
    };
    let Some(index) = vm.hold_getter_hint(owned, atom, base, slot, NO_CALL_LINK) else {
        return false;
    };
    let Some(dependency) = vm.getter_hint_dependency(index) else {
        return false;
    };
    set_target_hint(cx, ip, GETTER_HINT, index, dependency);
    let refresh = lane_row!(row_get_field_getter_refresh);
    bake_hint_answer(cx, ip, GETTER_HINT, index, vm.receiver_layout_hint(base), rests, u64::from(slot), refresh);
    true
}
