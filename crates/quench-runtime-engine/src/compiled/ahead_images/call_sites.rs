#[cfg(feature = "jit")]
use super::*;

/// Pushes the unbound call site of `function`'s record `record` to `callee`, unless `calls` or `sites` holds it.
#[cfg(feature = "jit")]
pub(super) fn push_unbound_call_site(
    sites: &mut Vec<aot_image::CallSite>,
    calls: &[aot_image::CallSite],
    function: u32,
    record: u32,
    callee: u32,
) {
    let named = |site: &aot_image::CallSite| {
        site.function == function && site.pc == record && site.callee == callee
    };
    if calls.iter().any(named) || sites.iter().any(named) {
        return;
    }
    sites.push(aot_image::CallSite {
        function,
        pc: record,
        callee,
        record: quench_bjit::call_record::CallRecord {
            callee: aot_image::unbound_callee(),
            ..Default::default()
        },
    });
}

/// The call sites of `function`'s `unit` that `facts` prove a callee for and no record of `calls` names: each a record
/// the image's loader keeps (`AotImage::calls`), unbound until the VM's call of the site binds it (`rebind_ahead_call`),
/// from which the lane's direct call reads its callee's words (`ProvenCall`). A call the unit inlines takes none.
#[cfg(feature = "jit")]
// HAND-WRITTEN [Meaning Call; Meaning MethodCall; lane handler; dispatches per opcode or row]
// Why: tests the Call and MethodCall meanings to collect call sites for the lane, deciding which rows are calls by hand.
// Delete by: a call query on the staged row (staged/call.rs) lists the sites, so this loop over meanings is dropped.
pub(super) fn lane_call_sites(
    unit: &lane_unit::Unit,
    function: u32,
    facts: &AotFacts,
    calls: &[aot_image::CallSite],
) -> Vec<aot_image::CallSite> {
    use quench_runtime::staged::meaning::{Meaning, means};
    let facts = facts.function_facts(function);
    let mut sites: Vec<aot_image::CallSite> = Vec::new();
    for (pc, instruction) in unit.instructions.iter().enumerate() {
        if !(means(*instruction, Meaning::Call) || means(*instruction, Meaning::MethodCall))
            || !super::base_region::callees::chains(*instruction)
        {
            continue;
        }
        let Some(Origin::Caller(record)) = unit.origins.get(pc).copied() else {
            continue;
        };
        // One record per function the call may reach: its one target, or each of a method read's closed set.
        for callee in facts.call_targets(record) {
            push_unbound_call_site(&mut sites, calls, function, record, callee);
        }
    }
    sites
}
