//! The descriptors of the field reads and stores a loop region's native code makes itself.

use super::field_reads::field_read_pcs;
use super::*;

/// The descriptors of the dynamic field reads of `region` native code makes itself.
pub(crate) fn native_field_loads(
    machine: &Vm,
    own: Option<&super::super::LaneView>,
    region: &crate::compiled::LoopRegion,
) -> Vec<Vec<std::rc::Rc<crate::compiled::NativeFieldLoad>>> {
    let (properties_base, properties_len) = machine.heap_reads().native_property_values();
    let available = machine.heap_reads().object_record_base().is_some()
        && !properties_base.is_null()
        && properties_len > 0;
    // Each read's lane record hint names the storage form its receivers had (`own_field_hint`),
    // which code that embeds its shapes guards whole. Base regions read the live cache instead,
    // whose entries name no form (the caller passes no view for one).
    let reads = field_read_pcs(region);
    region
        .fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            if available && region.inlining.is_none() && region.is_dynamic_field(index) {
                let hint = own
                    .zip(reads.get(index).copied().flatten())
                    .and_then(|(view, pc)| view.own_field_hint(pc));
                machine
                    .native_field_load_descriptors(field.cache_site)
                    .into_iter()
                    .map(|load| std::rc::Rc::new(crate::compiled::NativeFieldLoad {
                        formed: hint,
                        ..load
                    }))
                    .collect()
            } else {
                Default::default()
            }
        })
        .collect()
}

/// The descriptors of the stores of `region`, by cache site: native
/// code stores in place through the arms they give (`site_store_plan`), as a read does.
pub(crate) fn native_store_loads(
    machine: &Vm,
    region: &crate::compiled::LoopRegion,
    r: Registers,
) -> Vec<(u16, Vec<std::rc::Rc<crate::compiled::NativeFieldLoad>>)> {
    let available =
        machine.heap_reads().object_record_base().is_some() && region.inlining.is_none();
    store_sites(region)
        .into_iter()
        .filter(|_| available)
        .map(|site| (site, store_loads_or_entry(machine, region, site, r).into_iter().map(std::rc::Rc::new).collect()))
        .collect()
}

/// The cache sites of the stores of `region`, sorted and distinct. A receiver the region keeps stores through the
/// same arms: a store with no read of its field carries no projected slot (`Lowering::loop_stores`), and with no arm
/// it would leave. A store through a receiver the region never writes takes the live receiver's own slot as its edge
/// fact (`store_loads_or_entry`): with neither, its row runs the generic site path every iteration.
fn store_sites(region: &crate::compiled::LoopRegion) -> Vec<u16> {
    let invariant = region.instructions().iter().filter_map(|instruction| {
        instruction
            .field_store_register()
            .map(|_| instruction.cache_site_index())
    });
    let mut sites: Vec<u16> = region
        .dynamic_store_sites()
        .chain(
            region
                .field_store_sites
                .iter()
                .map(|store| store.cache_site),
        )
        .chain(invariant)
        .collect();
    sites.sort_unstable();
    sites.dedup();
    sites
}

/// A store site's loads: what its cache entry holds, or, where it holds none, the edge fact of the live receiver
/// the loop enters with (`Vm::native_field_load_of`). The latter needs a receiver register the loop never writes,
/// so the one object the entry saw is the one every iteration stores to; the entry guards its shape
/// (`osr_compile::loop_shapes`), and the store's row is planned from that shape, not from an observation.
fn store_loads_or_entry(
    machine: &Vm,
    region: &crate::compiled::LoopRegion,
    site: u16,
    r: Registers,
) -> Vec<crate::compiled::NativeFieldLoad> {
    let cached = machine.native_field_load_descriptors(site);
    if !cached.is_empty() {
        return cached;
    }
    let code = region.instructions();
    let Some(store) = code.iter().find(|instruction| {
        instruction.field_store_register().is_some() && instruction.cache_site_index() == site
    }) else {
        return cached;
    };
    let Some(receiver) = store.field_store_register() else {
        return cached;
    };
    if code.iter().any(|instruction| {
        instruction
            .written_registers()
            .any(|written| written == receiver)
    }) {
        return cached;
    }
    machine
        .native_field_load_of(site, r.get(receiver), store.atom_index())
        .into_iter()
        .collect()
}
