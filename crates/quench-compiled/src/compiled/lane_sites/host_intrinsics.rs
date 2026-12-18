//! Recognizes foldable Lua `math.*` `HostIntrinsic` reads on `_G.math` and from closure captures.

use super::*;
use quench_runtime::HostIntrinsic;

/// Lua `math.*` property name for each exact math intrinsic supported by BaseJIT rows.
fn intrinsic_math_name(intrinsic: HostIntrinsic) -> Option<&'static str> {
    Some(match intrinsic {
        HostIntrinsic::FloatSqrt => "sqrt",
        HostIntrinsic::ExactFloor => "floor",
        HostIntrinsic::ExactCeil => "ceil",
        HostIntrinsic::ExactAbs => "abs",
        HostIntrinsic::ExactMin => "min",
        HostIntrinsic::ExactMax => "max",
        _ => return None,
    })
}

/// Resolves a direct member read `value` (from `_G.math`) into `GlobalRead::HostIntrinsic`.
pub(super) fn host_intrinsic_member(
    value: Value,
    intrinsic: HostIntrinsic,
    holder: u32,
    cell: Option<StableCell>,
) -> Option<GlobalRead> {
    intrinsic_math_name(intrinsic)?;
    Some(GlobalRead::HostIntrinsic {
        value,
        intrinsic,
        holder,
        cell,
        from_capture: false,
    })
}

/// Resolves a captured value (e.g. `local floor = math.floor`) if it currently equals `_G.math.<op>`.
fn captured_host_intrinsic(vm: &mut Vm, value: Value) -> Option<GlobalRead> {
    let intrinsic = vm.resolve_host_intrinsic(value)?;
    let field = intrinsic_math_name(intrinsic)?;
    let math_atom = vm.intern_atom("math");
    let (math_obj, cell) = vm.stable_global_cell(math_atom)?;
    let field_atom = vm.intern_atom(field);
    if vm.own_plain_data(math_obj, field_atom) != Some(Some(value)) {
        return None;
    }
    let holder = vm.native_holder(math_obj)?;
    Some(GlobalRead::HostIntrinsic {
        value,
        intrinsic,
        holder,
        cell: Some(cell),
        from_capture: true,
    })
}

/// Maps live `LoadCapture` values at capture PCs into `GlobalRead::HostIntrinsic` entries.
pub(super) fn captured_host_intrinsics(
    vm: &mut Vm,
    captured: &[(usize, Value)],
) -> Vec<(usize, GlobalRead)> {
    captured
        .iter()
        .filter_map(|&(pc, value)| Some((pc, captured_host_intrinsic(vm, value)?)))
        .collect()
}
