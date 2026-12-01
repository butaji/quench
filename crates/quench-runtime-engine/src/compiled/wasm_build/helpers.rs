use super::*;

/// The entry call's result of `plan`, widened to a word and stored at `out` when the plan has one.
pub(super) fn store_entry_result(
    stage: &mut object_slots::Emit<'_, '_>,
    plan: &Plan,
    results: &[ir::Value],
    out: ir::Value,
) {
    use quench_runtime::staged::machine::{Lane, Unary};
    if let Some(ty) = plan.result {
        let value = match Kind::of(ty).expect("planned") {
            Kind::I32 => stage.raw_unary(Unary::ZeroExtend(Lane::I64), results[1]),
            Kind::I64 | Kind::Reference => results[1],
        };
        stage.raw_store(Lane::I64, MemFlagsData::trusted(), (value, false), out, 0);
    }
}
