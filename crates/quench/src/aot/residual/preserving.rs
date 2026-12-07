//! The allocation calls that keep their caller's floats in registers (`PRESERVING`, `closed_code::keep_floats`).
use super::lower::Edge;
use quench_layers::engine::closed_code::ir;
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;

/// The edge rows that keep every register but their result (`frames::quench_arena_allocate_preserving`, Cranelift's
/// `preserve_all`), by the row each stands in for. The System V convention keeps no float register across a call, so a
/// float live across an allocation's cold call spills on its hot path: such a call takes the preserving row, which
/// leaves it in registers, and any other the plain row, whose stub saves nothing (`closed_code::keep_floats`).
/// Measured (2026-12-07): raytrace 3.67M -> 3.48M Ir per run; the preserving stub at every allocation cost richards,
/// whose region sends its allocations the slow way, 0.8K Ir per run.
pub(super) const PRESERVING: [(Edge, Edge); 1] = [(Edge::ArenaAllocate, Edge::ArenaAllocatePreserving)];

/// `function`, whose calls of a `PRESERVING` row's plain stand-in that a float outlives take the preserving row.
pub(super) fn preserving(function: &mut ir::Function) {
    for (plain, preserving) in PRESERVING {
        let Some(plain) = callee(function, plain as u32) else {
            continue;
        };
        quench_layers::engine::closed_code::keep_floats(function, plain, |function| {
            let mut signature = function.dfg.signatures[function.dfg.ext_funcs[plain].signature].clone();
            signature.call_conv = ir::CallConv::PreserveAll;
            let signature = function.import_signature(signature);
            let name = function.declare_imported_user_function(ir::UserExternalName::new(
                NATIVE_FUNCTION_NAMESPACE,
                preserving as u32,
            ));
            function.import_function(ir::ExtFuncData {
                name: ir::ExternalName::user(name),
                signature,
                colocated: true,
                patchable: false,
            })
        });
    }
}

/// The reference `function` calls declaration `index` by, if it imports it.
fn callee(function: &ir::Function, index: u32) -> Option<ir::FuncRef> {
    function.dfg.ext_funcs.iter().find_map(|(callee, data)| match data.name {
        ir::ExternalName::User(name) => {
            let name = &function.params.user_named_funcs()[name];
            (name.namespace == NATIVE_FUNCTION_NAMESPACE && name.index == index).then_some(callee)
        }
        _ => None,
    })
}
