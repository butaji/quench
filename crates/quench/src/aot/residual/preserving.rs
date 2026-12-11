//! The edge rows a residual function calls with every register kept (Cranelift's `preserve_all`): an allocation a
//! float outlives (`PRESERVING`, `closed_code::keep_floats`), and the rare rows called through a trampoline that takes
//! their arguments as a frame record (`RECORDED`, `replay_support::preserving`).
use super::lower::{Edge, Module};
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
use quench_layers::engine::closed_code::ir;

/// The edge rows that keep every register but their result (`frames::quench_arena_allocate_preserving`, Cranelift's
/// `preserve_all`), by the row each stands in for. The System V convention keeps no float register across a call, so a
/// float live across an allocation's cold call spills on its hot path: such a call takes the preserving row, which
/// leaves it in registers, and any other the plain row, whose stub saves nothing (`closed_code::keep_floats`).
/// Measured (2026-12-07): raytrace 3.67M -> 3.48M Ir per run; the preserving stub at every allocation cost richards,
/// whose region sends its allocations the slow way, 0.8K Ir per run.
pub(super) const PRESERVING: [(Edge, Edge); 1] =
    [(Edge::ArenaAllocate, Edge::ArenaAllocatePreserving)];

/// The rows a residual function calls only on a rare path (an array's growth past its length), through a trampoline
/// each (`replay_support::preserving`) that keeps every register and takes the row's integer arguments as a frame
/// record behind one pointer (`closed_code::call`): the call clobbers nothing and fixes one register, so the values a
/// hot loop keeps live across the rare path stay in registers on every iteration.
const RECORDED: [Edge; 1] = [Edge::ArrayReserve];
/// The suffix of a recorded row's trampoline symbol: the row's own symbol, then this.
const RECORDED_SUFFIX: &str = "_preserving";
/// The Cranelift ISA (`TargetIsa::name`) whose images link the recorded rows' trampolines: x86-64's.
pub(super) const RECORDED_ISA: &str = "x64";

/// The symbol and signature an image imports edge row `index`, `name` of plain `signature`, by: a `PRESERVING` row
/// keeps every register; a `RECORDED` row, where the target links its trampoline, is that trampoline's.
pub(super) fn import(
    module: &Module<'_>,
    index: usize,
    name: &str,
    mut signature: ir::Signature,
) -> (String, ir::Signature) {
    let is = |edge: Edge| edge as usize == index;
    if PRESERVING.iter().any(|(_, preserving)| is(*preserving)) {
        signature.call_conv = ir::CallConv::PreserveAll;
    } else if module.preserving && RECORDED.into_iter().any(is) {
        signature.call_conv = ir::CallConv::PreserveAll;
        signature.params = vec![ir::AbiParam::new(module.pointer)];
        return (format!("{name}{RECORDED_SUFFIX}"), signature);
    }
    (name.to_owned(), signature)
}

/// `function`, whose calls of a `PRESERVING` row's plain stand-in that a float outlives take the preserving row.
pub(super) fn preserving(function: &mut ir::Function) {
    for (plain, preserving) in PRESERVING {
        let Some(plain) = callee(function, plain as u32) else {
            continue;
        };
        quench_layers::engine::closed_code::keep_floats(function, plain, |function| {
            let mut signature =
                function.dfg.signatures[function.dfg.ext_funcs[plain].signature].clone();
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
    function
        .dfg
        .ext_funcs
        .iter()
        .find_map(|(callee, data)| match data.name {
            ir::ExternalName::User(name) => {
                let name = &function.params.user_named_funcs()[name];
                (name.namespace == NATIVE_FUNCTION_NAMESPACE && name.index == index)
                    .then_some(callee)
            }
            _ => None,
        })
}
