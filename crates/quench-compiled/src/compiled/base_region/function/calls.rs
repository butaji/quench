//! The call rows of a stitch: a call's site or its chain (`call`), a native Math or global native a row computes
//! (`math_call`, `native_call`), and the definition a native call's callee is read from (`sole_definition`, `radix_is_ten`).

use super::*;
use crate::compiled::base_region::call_plan::MAX_NATIVE_ARGUMENTS;
use crate::compiled::region_facts::defining_write;
use super::super::call_plan::inline::{InlineSite, Proof};

/// The argument count of `parseInt(s, radix)`.
const PARSE_INT_WITH_RADIX_ARGC: u16 = 2;

/// The Number `parseInt`'s radix is when the radix is ten.
const PARSE_INT_RADIX_TEN: f64 = 10.0;

/// The row that completes the activation with the register `register` holds.
pub fn returned(register: Register) -> Decoded {
    Decoded {
        a: Some(Source::Register(register)),
        ..Decoded::step(Step::Return, None)
    }
}

/// A call: the row of a native callee a row computes (`math_call`, `native_call`), else the dispatch over its callees'
/// inlined sites where they inline (`dispatch`), else the call planner's chain; and where it returns its result
/// (`return f(x)`), the completion with it. A tail jump that reuses the
/// caller's frame for the callee's window is not made: the lane stack holds one activation per
/// native frame, and a leave rebuilds them (`lane_materialize_frames`), which a frame the callee
/// took over would leave inexact.
pub fn call(
    region: &LoopRegion,
    pc: u32,
    sites: &mut Sites,
    instruction: WideInstruction,
) -> Vec<What> {
    let (plain, returning) = instruction.split_return();
    let shape = CallShape {
        returning,
        ..CallShape::of(pc, plain, CallForm::Plain)
    };
    let native = math_call(region, sites, &shape).or_else(|| native_call(region, sites, &shape));
    if native.is_none()
        && let Some(arms) = sites.callees.inlined_calls(
            (sites.known, sites.targets),
            region,
            &mut sites.context,
            &shape,
        )
    {
        return dispatch(&shape, arms);
    }
    let first = native.unwrap_or_else(|| vec![called_row(sites, pc, shape)]);
    let completion = shape.returning.then(|| returned(shape.result));
    first.into_iter().chain(completion).map(What::Row).collect()
}

/// The parts of one callee's arm of a dispatch (`dispatch`): its guard, its site and their end.
const PARTS_PER_ARM: usize = 3;

/// The parts of a call whose callees inline (`arms`, one site each): each callee's identity guard on the callee register
/// (none where a Stable fact holds it, `Proof::Held`), its rows, and the jump past the call, or where the call returns its
/// result, the completion with it. A guard's miss branches to the next callee's guard (`What::Ahead`), and the last one's
/// leaves at the call, writing nothing: a monomorphic call is the dispatch over its one callee.
fn dispatch(shape: &CallShape, arms: Vec<InlineSite>) -> Vec<What> {
    let count = arms.len();
    let mut parts = Vec::with_capacity(PARTS_PER_ARM * count);
    for (index, site) in arms.into_iter().enumerate() {
        let last = index + 1 == count;
        if let Proof::Guard(callee, word) = site.proof {
            let guard = identity_row(callee, word);
            parts.push(if last {
                What::Row(guard)
            } else {
                What::Ahead(guard, PARTS_PER_ARM)
            });
        }
        parts.push(What::Site(site));
        if shape.returning {
            parts.push(What::Row(returned(shape.result)));
        } else if !last {
            let past = Some(shape.call_pc + 1);
            parts.push(What::Row(Decoded::number(Kind::Jump, None, None, None, past)));
        }
    }
    parts
}

/// The row that leaves unless the register `callee` holds exactly `word` (`Heap::Identity`).
fn identity_row(callee: Register, word: u64) -> Decoded {
    Decoded {
        hole: word,
        ..Decoded::heap(Heap::Identity, None, Some(Source::Register(callee)), None)
    }
}

/// The step row of a call the interpreter or the call chain makes, with what its callees may do to the caller's proofs
/// (`Decoded::call`).
pub fn called_row(sites: &Sites, pc: u32, shape: CallShape) -> Decoded {
    Decoded {
        call: sites.callees.call_effects(pc as usize),
        returns: sites.callees.call_returns(pc as usize),
        ..Decoded::step(Step::Call(shape), Some(shape.result))
    }
}

/// A method call (`o.m(x)`) whose callees inline: the site read of the method into the shape's scratch register
/// (`decode::site_read_row`, which leaves at the call where its entry does not answer, writing nothing), then the
/// dispatch over its callees' rows (`dispatch`), with the receiver as each callee's `this`. The scratch register stays
/// below the callees' windows, so a leave inside a callee finds the method there. `None` where it is no method call or
/// its callees do not inline.
pub fn method_call_inlined(
    region: &LoopRegion,
    pc: u32,
    sites: &mut Sites,
    instruction: WideInstruction,
) -> Option<Vec<What>> {
    let (plain, returning) = instruction.split_return();
    let scratch = sites.scratch;
    let shape =
        super::super::call_plan::method_shape(sites.known.program, plain, pc, scratch, returning)?;
    let method = shape.method?;
    let mut context = sites.context.clone();
    context.above(method.scratch);
    let arms = sites.callees.inlined_calls(
        (sites.known, sites.targets),
        region,
        &mut context,
        &shape,
    )?;
    sites.context = context;
    let read = What::Row(site_read_row(
        sites.known.reads,
        shape.this,
        method.cache_site,
        method.scratch,
    ));
    Some(std::iter::once(read).chain(dispatch(&shape, arms)).collect())
}

/// A call of a Math function (`Math.sqrt`, `math.floor`, etc.) whose callee comes from a member
/// read or captured intrinsic: guards identity when needed and runs the staged row inline.
pub fn math_call(region: &LoopRegion, sites: &Sites, shape: &CallShape) -> Option<Vec<Decoded>> {
    use quench_runtime::vm::global_facts::GlobalRead;
    (shape.form == CallForm::Plain && (1..=MAX_NATIVE_ARGUMENTS).contains(&shape.argc))
        .then_some(())?;
    let defined = defining_read(region, shape)?;
    match member_read(sites, region, defined)? {
        GlobalRead::NativeMember { value, native, holder, cell, .. } => {
            let operation = fold::math_row(native, shape)?;
            Some(member_call_rows(region, defined, shape, value, holder, cell, operation))
        }
        GlobalRead::HostIntrinsic { value, intrinsic, holder, cell, from_capture } => {
            host_intrinsic_math_rows(region, defined, shape, (value, intrinsic, holder, cell, from_capture))
        }
        _ => None,
    }
}

fn host_intrinsic_math_rows(
    region: &LoopRegion,
    defined: usize,
    shape: &CallShape,
    (value, intrinsic, holder, cell, from_capture): (
        quench_runtime::Value,
        quench_runtime::HostIntrinsic,
        u32,
        Option<quench_runtime::vm::global_facts::StableCell>,
        bool,
    ),
) -> Option<Vec<Decoded>> {
    let operation = fold::host_math_row(intrinsic, shape)?;
    if from_capture {
        return Some(vec![
            identity_row(shape.callee, value.to_bits()),
            Decoded { holder: Some(holder), cell, ..operation },
        ]);
    }
    Some(member_call_rows(region, defined, shape, value, holder, cell, operation))
}

/// The rows of a Math call whose callee is the member read at `defined`: the operation alone where that read is the callee's
/// only definition on every path to the call, else the identity guard of the callee, then the operation.
/// Where the read is the callee's only definition on every path to the call, the callee is the native while the code runs:
/// the holder's exact shape is held (a change of its values retires the body, and a call that retires it leaves the body
/// at its return), as `fold::pairs` holds it for a folded call. The identity guard is then none.
fn member_call_rows(
    region: &LoopRegion,
    defined: usize,
    shape: &CallShape,
    value: quench_runtime::Value,
    holder: u32,
    cell: Option<quench_runtime::vm::global_facts::StableCell>,
    operation: Decoded,
) -> Vec<Decoded> {
    if sole_definition(
        region,
        defined,
        (shape.call_pc - region.header) as usize,
        shape.callee,
    ) {
        return vec![Decoded {
            holder: Some(holder),
            cell,
            ..operation
        }];
    }
    vec![identity_guard(value, holder, shape.callee), operation]
}

/// The identity guard of the native `value` in the register `callee`, which holder `holder`'s own slot holds.
fn identity_guard(value: quench_runtime::Value, holder: u32, callee: Register) -> Decoded {
    Decoded {
        holder: Some(holder),
        ..identity_row(callee, value.to_bits())
    }
}

/// Whether the read at the local index `defined` of `region` is the only definition of `callee` that reaches the call at `local`:
/// no instruction between writes `callee`, and no jump lands in the span from the read to the call (a path into the span would
/// skip the read, and a resume stub at a PC in it runs what the interpreter reached only through the read).
pub fn sole_definition(
    region: &LoopRegion,
    defined: usize,
    local: usize,
    callee: Register,
) -> bool {
    let code = region.instructions();
    let jumped_into = code
        .iter()
        .filter(|instruction| instruction.op().control_flow_layout().jumps())
        .filter_map(|instruction| {
            (instruction.jump_target() as usize).checked_sub(region.header as usize)
        })
        .any(|target| (defined + 1..=local).contains(&target));
    // The last write before the call is past the read exactly when some write falls between them.
    let written_between =
        defining_write(code, local, callee).is_some_and(|written| written > defined);
    !jumped_into && !written_between
}

/// A call of a native a row computes from its arguments, whose callee the call's definition holds by identity: `parseInt(s)` and
/// `parseInt(s, 10)` (the global name's `GlobalRead::NativeSlot`), and `s.charCodeAt(i)` (the method read's
/// `GlobalRead::NativeMember`, whose receiver is the call's `this`). The identity is guarded as `math_call` guards it; the row
/// leaves at the call, where its operands are not the ones it computes, and the definition's own row (the global read, the method
/// read) stays, so the interpreter's call finds the callee in place.
pub fn native_call(
    region: &LoopRegion,
    sites: &Sites,
    shape: &CallShape,
) -> Option<Vec<Decoded>> {
    (shape.form == CallForm::Plain).then_some(())?;
    let local = (shape.call_pc - region.header) as usize;
    let defined = defining_read(region, shape)?;
    let (value, native, holder) = native_global(sites, region, defined)?;
    let row = native_row(region, sites, local, shape, native)?;
    Some(vec![identity_guard(value, holder, shape.callee), row])
}

fn native_global(
    sites: &Sites,
    region: &LoopRegion,
    defined: usize,
) -> Option<(
    quench_runtime::Value,
    quench_runtime::tier_surface::Native,
    u32,
)> {
    use quench_runtime::vm::global_facts::GlobalRead;
    let (value, native, holder) = match *sites
        .known
        .globals?
        .get(&(region.header as usize + defined))?
    {
        GlobalRead::NativeSlot {
            value,
            native,
            holder,
            ..
        }
        | GlobalRead::NativeMember {
            value,
            native,
            holder,
            ..
        } => (value, native, holder),
        GlobalRead::Constant(_)
        | GlobalRead::Stable { .. }
        | GlobalRead::Frozen { .. }
        | GlobalRead::Slot(_)
        | GlobalRead::Lexical(_)
        | GlobalRead::Held(_)
        | GlobalRead::Dynamic
        | GlobalRead::HostIntrinsic { .. } => return None,
    };
    Some((value, native, holder))
}

fn native_row(
    region: &LoopRegion,
    sites: &Sites,
    local: usize,
    shape: &CallShape,
    native: quench_runtime::tier_surface::Native,
) -> Option<Decoded> {
    use quench_runtime::tier_surface::Native;
    let row = match native {
        Native::ParseInt
            if shape.argc == 1
                || (shape.argc == PARSE_INT_WITH_RADIX_ARGC
                    && radix_is_ten(region, sites, local, shape.window.offset(1))) =>
        {
            Decoded::heap(
                Heap::ParseInt,
                Some(shape.result),
                Some(Source::Register(shape.window)),
                None,
            )
        }
        Native::StringCharCodeAt if shape.argc == 1 => Decoded::heap(
            Heap::CharCodeAt,
            Some(shape.result),
            Some(Source::Register(shape.this)),
            Some(Source::Register(shape.window)),
        ),
        _ => return None,
    };
    Some(row)
}

/// Whether `register` holds the Number 10 at the instruction `local` of the region: the last write before it is a `LoadConst`
/// of 10 (`parseInt`'s radix).
pub fn radix_is_ten(
    region: &LoopRegion,
    sites: &Sites,
    local: usize,
    register: Register,
) -> bool {
    let code = region.instructions();
    let Some(at) = defining_write(code, local, register) else {
        return false;
    };
    let load = code[at];
    quench_runtime::staged::meaning_facts::loaded_constant_index(load)
        .and_then(|index| sites.known.constants.get(index))
        .and_then(|value| value.as_number())
        == Some(PARSE_INT_RADIX_TEN)
}

/// The last instruction before `shape`'s call that writes its callee register: the read the callee was defined by.
fn defining_read(region: &LoopRegion, shape: &CallShape) -> Option<usize> {
    let local = (shape.call_pc - region.header) as usize;
    defining_write(region.instructions(), local, shape.callee)
}

/// The global read the defined register's instruction names, when it is a native member of a global.
fn member_read(
    sites: &Sites,
    region: &LoopRegion,
    defined: usize,
) -> Option<quench_runtime::vm::global_facts::GlobalRead> {
    Some(
        *sites
            .known
            .globals?
            .get(&(region.header as usize + defined))?,
    )
}
