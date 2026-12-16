//! The in-place bodies the lane's call handlers hand the staged in-place call
//! (`call_native::step_in_place_call_of`): a builtin's steady case, a Math function's row.
use quench_runtime::staged::Arenas;
use super::*;

/// The steady case of builtin row `ROW`'s native (`call_native::InPlaceBody`): `Vm::steady_native_value`,
/// or for a RegExp method its steady call (`Vm::steady_regexp_call`), entered from the site without the
/// general native protocol; an error that call raises is kept in `raised` for the handler to complete.
pub(super) struct SteadyLane<'a, const ROW: u8> {
    pub(super) cx: *mut LaneContext,
    pub(super) i: &'a LaneInstruction,
    pub(super) raised: Option<JsError>,
}

impl<const ROW: u8> quench_runtime::staged::call_native::InPlaceBody<Concrete<Arenas>>
    for SteadyLane<'_, ROW>
{
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn in_place_value(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        receiver: u64,
        arguments: u64,
        _miss: (),
    ) -> Option<u64> {
        let native = const { row_native(ROW) };
        let count = usize::from(ImmediateLayout::argument_count(self.i.imm()));
        // SAFETY: `in_place_call`'s window; the running lane's context, whose program outlives the run.
        let (args, vm) = unsafe { (window_at(arguments, count), vm(self.cx)) };
        let receiver = Value::from_bits(receiver);
        if !const { row_native(ROW).is_regexp_match() } {
            return vm
                .steady_native_value(native, receiver, args)
                .map(Value::to_bits);
        }
        let (code, used) = (
            unsafe { &*(*self.cx).code },
            ImmediateLayout::call_result_used_in_lane(self.i.imm()),
        );
        kept_outcome(
            &mut self.raised,
            args.first()
                .and_then(|&subject| vm.steady_regexp_call(code, native, receiver, subject, used)),
        )
    }
}

/// An in-place body's value word for a steady call's `outcome`: its value, or `None` with an error it
/// raised kept in `raised` for the handler to complete.
pub(crate) fn kept_outcome(
    raised: &mut Option<JsError>,
    outcome: Option<Result<Value, JsError>>,
) -> Option<u64> {
    match outcome? {
        Ok(value) => Some(value.to_bits()),
        Err(error) => {
            *raised = Some(error);
            None
        }
    }
}

/// The interpreter's in-place body of a Math function (`call_native::InPlaceBody`): its staged row of Number
/// arguments over the call's window of `count` values (`call_native::concrete_math_call`).
pub(crate) struct MathLane {
    pub(super) call: quench_runtime::staged::call_native::MathCall,
    pub(super) count: usize,
}

impl MathLane {
    /// The body for the call at `i` of `callee`, where it is a Math function of a staged row
    /// (`number::math_call`); `None` for any other callee.
    pub(crate) fn of(vm: &Vm, callee: Value, i: &LaneInstruction) -> Option<Self> {
        let Some(FunctionKind::Native(native)) = vm.function_record(callee).map(FunctionRecord::kind)
        else {
            return None;
        };
        let count = usize::from(ImmediateLayout::argument_count(i.imm()));
        Some(Self {
            call: quench_runtime::vm::number::math_call(native)?,
            count,
        })
    }
}

impl quench_runtime::staged::call_native::InPlaceBody<Concrete<Arenas>> for MathLane {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn in_place_value(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _receiver: u64,
        arguments: u64,
        _miss: (),
    ) -> Option<u64> {
        // SAFETY: `in_place_call`'s window.
        quench_runtime::staged::call_native::concrete_math_call(self.call, unsafe {
            window_at(arguments, self.count)
        })
        .map(Value::to_bits)
    }
}
