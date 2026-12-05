use super::*;

/// The cell kind a live identity counts as in the object lifetime rows.
fn lifetime_cell_kind(heap: &Heap, identity: Value) -> CellKind {
    if identity.direct_object_index().is_some() {
        CellKind::Object
    } else if identity.direct_array_index().is_some() {
        CellKind::Array
    } else {
        heap.get(identity).map_or(CellKind::Object, Heap::cell_kind)
    }
}

impl MemoryProfile {
    pub(super) fn report_object_lifetimes(&self, phase: &str, heap: &Heap) {
        let mut rows = self.object_lifetimes.clone();
        heap.for_each_live_value(|identity| {
            let Some(index) = self.identity_slots.get(&identity).copied() else {
                return;
            };
            let Some(object) = heap.object(identity) else {
                return;
            };
            let lifetime = ObjectLifetime {
                site: self.object_sites[index],
                kind: lifetime_cell_kind(heap, identity) as u8,
                allocated: self.object_allocated_slots[index],
                peak: self.object_peak_slots[index],
                death: None,
                checkpoint: Some(heap.properties.len(object.properties()) as u32),
            };
            *rows.entry(lifetime).or_default() += 1;
        });
        let mut rows = rows.into_iter().collect::<Vec<_>>();
        rows.sort_unstable_by_key(|(row, _)| {
            (
                row.site,
                row.kind,
                row.allocated,
                row.peak,
                row.death.unwrap_or(u32::MAX),
                row.checkpoint.unwrap_or(u32::MAX),
            )
        });
        for (row, count) in rows {
            self.report_lifetime_row(phase, row, count);
        }
    }

    fn report_lifetime_row(&self, phase: &str, row: ObjectLifetime, count: u64) {
        let site = self.sites[row.site as usize];
        let (program, function, pc) = site.map_or((None, None, None), |site| {
            (Some(site.program), Some(site.function), Some(site.pc))
        });
        eprintln!(
            "{{\"kind\":\"quench-object-property-lifetime\",\"phase\":\"{phase}\",\"site\":{},\"program\":{},\"function\":{},\"pc\":{},\"cell_kind\":\"{}\",\"slots_at_allocation\":{},\"peak_slots\":{},\"slots_at_death\":{},\"slots_at_checkpoint\":{},\"lifecycle\":\"{}\",\"count\":{}}}",
            row.site,
            json_number(program),
            json_number(function),
            json_number(pc),
            CellKind::NAMES[row.kind as usize],
            row.allocated,
            row.peak,
            json_number(row.death),
            json_number(row.checkpoint),
            if row.death.is_some() { "freed" } else { "live" },
            count,
        );
    }
}
