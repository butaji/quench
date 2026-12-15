//! The entry of a published body (`enter_published_body`) on the lane's activation, and the start of a
//! root frame at its first instruction where an AOT image holds its body (`enter_frame_body`).
use super::*;
use crate::compiled::lane_words::code_memo;
use crate::compiled::{EntryCall, EntryPath, EntrySite};

/// The one entry of `function`'s published body, from a prologue record `ip` or a frame's first instruction
/// (`enter_frame_body`); an AOT image's body installs at the first entry. The lane continues where the run ends.
pub(crate) fn enter_published_body(
    cx: *mut LaneContext,
    ip: Ip,
    r: Registers,
    view: Carried,
    function: u32,
    binds_this: bool,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    // SAFETY: the activation just set the context to its own function's.
    let (program, base, code) = unsafe { ((*cx).program, (*cx).base, &*(*cx).code) };
    // SAFETY: the program's views outlive the lane run; this record is the view's.
    let own = unsafe { own_view_in_lane(cx, function) }
        .expect("a published body's entry runs in its view");
    if image_body_declined(cx, vm, own, function, program, code) {
        own.release_from_tier();
        return Resumed::At(r, base, Carried::script_in(cx, view));
    }
    let mut leased = None;
    let Some(method) = entry_method(own, &mut leased) else {
        // SAFETY: the program's views and code memo outlive the lane run.
        own.settle_retired_body(unsafe { code_memo(cx) });
        return Resumed::At(r, base, Carried::script_in(cx, view));
    };
    // A body whose rows write past the frame's registers runs where the frame's storage reaches them.
    let reaches = frame_reaches_in_lane(cx, method.caller_registers(), method.frame_reach());
    if !reaches || !body_admits_in_lane(cx, method, NO_PENDING_ACTIVATIONS) {
        return unadmitted_entry(cx, vm, method, reaches, (r, base, view));
    }
    let left = run_entry_body(cx, vm, method, (program, code), r, binds_this, None);
    body_concluded_in_lane(cx, r, ip, own, method, left, function)
}

/// A published entry whose body the lane does not admit: the lane grows in place where the body's
/// recovery room asks and the entry runs again from its registers; otherwise the body is refused.
fn unadmitted_entry(
    cx: *mut LaneContext,
    vm: &mut Vm,
    method: &crate::compiled::LaneMethod,
    reaches: bool,
    (r, base, view): (Registers, Ip, Carried),
) -> Resumed {
    if reaches && body_prepare_recovery_in_lane(cx, method) {
        // The lane grew in place: its registers moved, so the entry runs again from them. A second
        // entry finds the room grown, and does not grow again.
        // SAFETY: the context is the running lane's, and its registers are the grown window.
        return Resumed::At(unsafe { (*cx).registers }, base, Carried::script_in(cx, view));
    }
    vm.programs.tier_events().record(Event::Refused);
    Resumed::At(r, base, Carried::script_in(cx, view))
}

/// The body `own` is entered with, or `None` where its view holds none: the cell's body, borrowed (its publication
/// wrote it there once, and the view pins it while the run lasts, `cell_method`), else one leased from the view
/// into `leased`. A body a lifecycle edge retired gives its prologue back and warms again.
pub(super) fn entry_method<'a>(
    own: &'a LaneView,
    leased: &'a mut Option<std::rc::Rc<crate::compiled::LaneMethod>>,
) -> Option<&'a crate::compiled::LaneMethod> {
    match own.cell_method() {
        Some(method) => Some(method),
        None => {
            let method = own.body_view_in_lane()?;
            Some(&**leased.insert(method))
        }
    }
}

/// Whether `own`'s entry finds no body and the AOT image's body for `function` declines to be specialized
/// from it (`enter_published_body`).
fn image_body_declined(
    cx: *mut LaneContext,
    vm: &Vm,
    own: &LaneView,
    function: u32,
    program: ProgramId,
    code: &ResidualProgram,
) -> bool {
    // A function of a program with a loaded AOT image takes the image's body at its first entry, no warm-up.
    // One the image holds no lane body for gives its prologue back, once: its entries run its records,
    // not this path and the image lookup again (as `tier_enter_in_lane` releases a declined body).
    !own.entry_published()
        && own.body_view_in_lane().is_none()
        && !own.declined_in_lane()
        && vm.holds_ahead_image(program, code)
        && {
            specialize_in_lane(cx, own, function, &[], false);
            own.body_view_in_lane().is_none()
        }
}

/// Runs the entry body `method` of the entered frame over `registers`: nested under a body that is
/// running, else as the lane's own run (`enter_published_body`).
fn run_entry_body(
    cx: *mut LaneContext,
    vm: &mut Vm,
    method: &crate::compiled::LaneMethod,
    (program, code): (ProgramId, &ResidualProgram),
    r: Registers,
    binds_this: bool,
    resume: Option<usize>,
) -> crate::compiled::LaneExit {
    let receiver = entry_receiver_in_lane(cx, binds_this);
    // SAFETY: the activation just set the context to its own captures.
    let captures = unsafe { (*cx).registers }.capture();
    // A frame entered while another body runs keeps that body's entry words (`EntryPath::Nested`).
    let kind = if crate::compiled::body_running_in_lane() {
        EntryPath::Nested
    } else {
        EntryPath::Top
    };
    let site = EntrySite {
        method,
        program,
        residual: code,
        registers: r.0,
        receiver,
        captures,
        lane_context: cx.cast(),
        resume,
    };
    let call = EntryCall {
        direct_calls: direct_calls_in_lane(cx),
        materialized: false,
    };
    vm.run_lane_method(kind, site, call)
}

/// The one resume lookup: the live lane body of `function` and the resume stub that re-enters it at `pc`
/// (`LaneMethod::resumes`), with the view it belongs to. `None` where the interpreter runs `pc`.
/// Every resume of a suspended activation makes it (`resume_frame_in_lane`).
pub(crate) fn resume_target_in_lane<'a>(
    cx: *mut LaneContext,
    function: u32,
    pc: usize,
    leased: &'a mut Option<std::rc::Rc<crate::compiled::LaneMethod>>,
) -> Option<(&'a LaneView, &'a crate::compiled::LaneMethod, usize)> {
    // SAFETY: the context's views table lives as long as its program entry.
    let own = unsafe { own_view_in_lane(cx, function) }?;
    let method = entry_method(own, leased)?;
    let stub = method
        .resumes
        .stub(pc as u32)
        .filter(|_| method._code.is_some())?;
    Some((own, method, stub))
}

/// Continues the materialized frame `frame` at its resume point on the lane. The target is the resume stub of the
/// function's live lane body at that pc (`resume_target_in_lane`), where the body's frame holds the room it runs in;
/// else the interpreter record (`enter_frame_in_lane`).
pub(crate) fn resume_frame_in_lane(cx: *mut LaneContext, frame: usize) -> Resumed {
    let vm = unsafe { vm(cx) };
    let function = vm.frames[frame].function;
    let pc = vm.frames[frame].pc;
    let mut leased = None;
    let Some((own, method, stub)) = resume_target_in_lane(cx, function, pc, &mut leased) else {
        return enter_frame_in_lane(cx, frame, pc);
    };
    let (r, ip, _) = frame_state_in_lane(cx, frame, pc);
    if !stub_admitted_in_lane(cx, method) {
        return enter_frame_in_lane(cx, frame, pc);
    }
    enter_stub_in_lane(cx, own, method, (r, ip), (stub, pc), function)
}

/// Whether the lane admits a run of the resume stub's body `method` on the activation it holds: its rows reach
/// the frame's storage and the lane has the room they need (`resume_frame_in_lane`, `enter_suspended_in_lane`).
fn stub_admitted_in_lane(cx: *mut LaneContext, method: &crate::compiled::LaneMethod) -> bool {
    frame_reaches_in_lane(cx, method.caller_registers(), method.frame_reach())
        && body_admits_in_lane(cx, method, NO_PENDING_ACTIVATIONS)
}

/// How a suspended frame's activation enters (`enter_suspended_in_lane`): at its resume point, running the
/// resume stub there (`Resumes`), or at the record of its suspension, where an error then raises (`Raises`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entering {
    Resumes,
    Raises,
}

/// The activation of a suspended frame (`generator_windows`, `JobWindow::enter`), installed on `registers`
/// (`install_entry_in_lane`) and entered at `pc` of its function: the resume stub of the live lane body there
/// when `entering` resumes and the stub is admitted, else the interpreter record at `pc`.
///
/// # Safety
/// `registers` holds the callee's registers, which nothing else writes while it runs, and `pc` is a record of
/// the entry's view.
pub(crate) unsafe fn enter_suspended_in_lane(
    cx: *mut LaneContext,
    entry: &PreparedEntry,
    registers: *mut Value,
    pc: usize,
    entering: Entering,
) -> Resumed {
    install_entry_in_lane(cx, entry, registers);
    // SAFETY: the install made the context's base the entry's view's records.
    let ip = unsafe { (*cx).base.add(pc) };
    let r = Registers(registers);
    let mut leased = None;
    match resume_target_in_lane(cx, entry.function, pc, &mut leased) {
        Some((own, method, stub))
            if entering == Entering::Resumes && stub_admitted_in_lane(cx, method) =>
        {
            enter_stub_in_lane(cx, own, method, (r, ip), (stub, pc), entry.function)
        }
        _ => Resumed::At(r, ip, Carried::script(cx)),
    }
}

/// The record a lane start continues at after `resumed` (`enter_frame_body`, `JobWindow::enter`): the registers and
/// accumulator it resumed with become the context's, which the lane dispatches from.
pub(crate) fn resumed_start_in_lane(cx: *mut LaneContext, resumed: Resumed) -> Ip {
    match resumed {
        Resumed::Exit(ip) => ip,
        // SAFETY: the lane dispatches from the context's state (`dispatch_in_lane`).
        Resumed::At(r, ip, carried) => unsafe {
            (*cx).registers = r;
            (*cx).resumed_acc = carried.acc;
            ip
        },
    }
}

/// Runs `method` from its resume stub at `stub` on the frame's registers `r` (`resume_frame_in_lane`,
/// `enter_suspended_in_lane`). A guard the stub's rows fail before any record runs leaves at `pc` for the lens,
/// as a leave of the body does (`body_resume_at_in_lane`).
fn enter_stub_in_lane(
    cx: *mut LaneContext,
    own: &LaneView,
    method: &crate::compiled::LaneMethod,
    (r, ip): (Registers, Ip),
    (stub, pc): (usize, usize),
    function: u32,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    // SAFETY: the frame just became the lane's running activation.
    let (program, code) = unsafe { ((*cx).program, &*(*cx).code) };
    let binds_this = function_binds_this(code, function);
    let left = run_entry_body(cx, vm, method, (program, code), r, binds_this, Some(stub));
    if matches!(left, crate::compiled::LaneExit::Entry) {
        // An entry leave carries no sig, so the frame enters the checked entry.
        let (frame, left) = body_resume_at_in_lane(cx, innermost_frame_in_lane(cx).retire(), r, own, pc, &Default::default());
        return body_resumed_in_lane(cx, ip, run_frame(cx, frame, left));
    }
    body_concluded_in_lane(cx, r, ip, own, method, left, function)
}

/// Whether `function` reads its receiver: every function but an arrow binds `this` (the entry word
/// `enter_stub_in_lane` and `enter_frame_body` pass).
fn function_binds_this(code: &ResidualProgram, function: u32) -> bool {
    code.function_get(function as usize)
        .is_some_and(|body| !body.kind.is_arrow())
}

/// A root frame's start at its first instruction where the program has an AOT image: the record or exit
/// the run continues at after `enter_published_body`; `None` without an image.
pub(crate) fn enter_frame_body(cx: *mut LaneContext, function: u32) -> Option<Ip> {
    // SAFETY: the context is the root frame's (`context_for_start`); the program's views outlive the lane run.
    let (program, base, code, registers) =
        unsafe { ((*cx).program, (*cx).base, &*(*cx).code, (*cx).registers) };
    unsafe { vm(cx) }.programs.ahead_images(program, code)?;
    unsafe { own_view_in_lane(cx, function) }?;
    let binds_this = function_binds_this(code, function);
    Some(resumed_start_in_lane(
        cx,
        enter_published_body(
            cx,
            base,
            registers,
            Carried::script(cx),
            function,
            binds_this,
        ),
    ))
}
