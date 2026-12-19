//! Per-origin metadata remapping from caller/callee PCs onto flattened inlined unit offsets.

use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::ResidualProgram;
use quench_runtime::tier_surface::TypedArrayKind;
use quench_runtime::vm::Vm;
use quench_runtime::vm::engine_types::{LaneView, SpecializedRegion};
use quench_runtime::vm::global_facts::{GlobalRead, GlobalReads, GlobalTable};

use crate::compiled::lane_interface::{region_operand_specializations, typed_element_kind};
use crate::compiled::lane_sites::CompiledLaneSitesVm;
use crate::compiled::osr_compile::loop_unit;

use super::super::inline::InlinedUnit;
use super::super::input::{AnalysisFacts, analyze_text_facts, compute_widened_specs};

fn unique_functions(unit: &InlinedUnit) -> Vec<(u32, usize)> {
    let mut fns: Vec<(u32, usize)> = unit
        .spans
        .iter()
        .map(|s| (s.function_id, s.caller_len))
        .collect();
    fns.sort_unstable_by_key(|&(id, _)| id);
    fns.dedup_by_key(|e| e.0);
    fns
}

fn view_of(vm: &Vm, function_id: u32) -> Option<&LaneView> {
    let views = vm.programs.views_in_lane(vm.active.program)?;
    let entry = views.get(function_id as usize)?;
    quench_runtime::vm::program_store::derived_lane_view(entry)
}

pub(super) fn remap_globals(
    vm: &mut Vm,
    program: &ResidualProgram,
    unit: &InlinedUnit,
) -> GlobalReads {
    let tables: Vec<(u32, GlobalReads)> = unique_functions(unit)
        .into_iter()
        .map(|(fn_id, _)| {
            let body = program.function(fn_id as usize);
            let reads = vm.global_table(program, fn_id, &loop_unit(body), GlobalTable::Lane);
            (fn_id, reads)
        })
        .collect();
    let entries: Vec<(usize, GlobalRead)> = unit
        .origin_map
        .iter()
        .enumerate()
        .filter_map(|(u_off, &(fn_id, orig_pc))| {
            let pos = tables.binary_search_by_key(&fn_id, |(id, _)| *id).ok()?;
            let read = tables[pos].1.get(&(orig_pc as usize)).copied()?;
            Some((u_off, read))
        })
        .collect();
    entries.into_iter().collect()
}

pub(super) fn remap_analysis(
    program: &ResidualProgram,
    unit: &InlinedUnit,
    admitted: &BitSet,
) -> AnalysisFacts {
    let tables: Vec<(u32, AnalysisFacts)> = unique_functions(unit)
        .into_iter()
        .map(|(fn_id, len)| {
            let mut fn_admitted = BitSet::new(len);
            for (u_off, &(id, orig_pc)) in unit.origin_map.iter().enumerate() {
                if id == fn_id && admitted.contains(u_off) && (orig_pc as usize) < len {
                    fn_admitted.insert(orig_pc as usize);
                }
            }
            (fn_id, analyze_text_facts(program, fn_id, 0, len, &fn_admitted))
        })
        .collect();
    let unit_len = unit.instructions.len();
    let mut out = AnalysisFacts {
        no_overflow: BitSet::new(unit_len),
        no_neg_zero: BitSet::new(unit_len),
        non_negative_index: BitSet::new(unit_len),
        within_bounds: BitSet::new(unit_len),
    };
    for (u_off, &(fn_id, orig_pc)) in unit.origin_map.iter().enumerate() {
        let Ok(pos) = tables.binary_search_by_key(&fn_id, |(id, _)| *id) else {
            continue;
        };
        let src = &tables[pos].1;
        let pc = orig_pc as usize;
        if src.no_overflow.contains(pc) {
            out.no_overflow.insert(u_off);
        }
        if src.no_neg_zero.contains(pc) {
            out.no_neg_zero.insert(u_off);
        }
        if src.non_negative_index.contains(pc) {
            out.non_negative_index.insert(u_off);
        }
        if src.within_bounds.contains(pc) {
            out.within_bounds.insert(u_off);
        }
    }
    out
}

pub(super) fn remap_specs(
    vm: &Vm,
    unit: &InlinedUnit,
) -> (BitSet, Box<[Option<TypedArrayKind>]>) {
    let tables: Vec<(u32, BitSet, Vec<Option<TypedArrayKind>>)> = unique_functions(unit)
        .into_iter()
        .map(|(fn_id, len)| {
            let specs = region_operand_specializations(
                vm,
                vm.active.program,
                fn_id,
                0..=len.saturating_sub(1),
            );
            let widened = compute_widened_specs(&specs);
            let view = view_of(vm, fn_id);
            let typed = (0..len)
                .map(|pc| view.and_then(|v| typed_element_kind(v, pc)))
                .collect();
            (fn_id, widened, typed)
        })
        .collect();
    let unit_len = unit.instructions.len();
    let mut widened = BitSet::new(unit_len);
    let mut typed_rows = vec![None; unit_len];
    for (u_off, &(fn_id, orig_pc)) in unit.origin_map.iter().enumerate() {
        let Ok(pos) = tables.binary_search_by_key(&fn_id, |(id, _, _)| *id) else {
            continue;
        };
        let pc = orig_pc as usize;
        if tables[pos].1.contains(pc) {
            widened.insert(u_off);
        }
        typed_rows[u_off] = tables[pos].2.get(pc).copied().flatten();
    }
    (widened, typed_rows.into_boxed_slice())
}

pub(super) fn collect_site_owners(vm: &Vm, unit: &InlinedUnit) -> Box<[u32]> {
    let mut owners = Vec::new();
    for (fn_id, len) in unique_functions(unit) {
        let Some(view) = view_of(vm, fn_id) else {
            continue;
        };
        let base = view.records.base();
        // SAFETY: `has_feedback_at(base)` holds only when feedback owners exist for every PC in the view.
        if !unsafe { SpecializedRegion::has_feedback_at(base) } {
            continue;
        }
        for pc in 0..len.min(view.records.len()) {
            owners.push(unsafe { SpecializedRegion::site_owner(base, pc) });
        }
    }
    owners.sort_unstable();
    owners.dedup();
    owners.into_boxed_slice()
}

pub(super) fn synthesize_this_fields(
    code: &[quench_runtime::bytecode::WideInstruction],
    table: &mut [Option<Vec<std::rc::Rc<crate::compiled::NativeFieldLoad>>>],
) {
    use crate::compiled::object_slots::NativeFieldLoadOps1;
    use quench_runtime::bytecode::Atom;
    let mut observed: Vec<(Atom, std::rc::Rc<crate::compiled::NativeFieldLoad>)> = Vec::new();
    let mut sites: Vec<(Atom, u16)> = Vec::new();
    for &insn in code {
        let Some((atom, site)) = this_field_site(insn) else {
            continue;
        };
        sites.push((atom, site));
        if let Some(Some(loads)) = table.get(usize::from(site))
            && let [load] = loads.as_slice()
            && load.holder.is_none()
            && !load.function_shape
            && !load.guessed()
            && !load.absent
            && !observed.iter().any(|(a, _)| *a == atom)
        {
            observed.push((atom, load.clone()));
        }
    }
    for (atom, site) in sites {
        let idx = usize::from(site);
        if table.get(idx).is_some_and(|s| s.as_ref().is_none_or(Vec::is_empty))
            && let Some((_, load)) = observed.iter().find(|(a, _)| *a == atom)
        {
            table[idx] = Some(vec![load.clone()]);
        }
    }
}

fn this_field_site(
    insn: quench_runtime::bytecode::WideInstruction,
) -> Option<(quench_runtime::bytecode::Atom, u16)> {
    use quench_runtime::bytecode::{FieldBase, FieldLookup};
    use quench_runtime::staged::Operation;
    match Operation::<u64, ()>::of(insn)? {
        Operation::GetField {
            base,
            lookup: FieldLookup::Atom { atom, cache_site, .. },
            ..
        } if base == FieldBase::THIS => Some((atom, cache_site)),
        Operation::SetField { base: None, atom, site, .. } => Some((atom, site)),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CalleeOrigin {
    Field(quench_runtime::bytecode::Atom),
    Capture(u16, u16),
}

pub(super) fn synthesize_math_natives(
    program: &ResidualProgram,
    code: &[quench_runtime::bytecode::WideInstruction],
    natives: &mut [Option<(quench_runtime::value::Value, quench_runtime::tier_surface::Native, u32)>],
) {
    use quench_runtime::staged::{CallOperation, Callee, DecodeContext, Operation};
    use quench_runtime::vm::number::math_call;
    let ctx = DecodeContext::of(program);
    let mut known: Vec<(CalleeOrigin, (quench_runtime::value::Value, quench_runtime::tier_surface::Native, u32))> = Vec::new();
    let mut sites: Vec<(usize, CalleeOrigin)> = Vec::new();
    for (pc, &insn) in code.iter().enumerate() {
        let Some(Operation::Call(CallOperation::Site(site))) =
            Operation::<u64, ()>::decode_projected(insn, ctx, (|| (), ()), false)
        else {
            continue;
        };
        let Callee::Register(callee_reg) = site.callee else { continue };
        let Some(origin) = prior_callee_origin(code, pc, callee_reg) else { continue };
        sites.push((pc, origin));
        if let Some(Some(entry)) = natives.get(pc)
            && math_call(entry.1).is_some_and(|c| c.is_row())
            && !known.iter().any(|(o, _)| *o == origin)
        {
            known.push((origin, *entry));
        }
    }
    for (pc, origin) in sites {
        if natives.get(pc).is_some_and(Option::is_none)
            && let Some((_, entry)) = known.iter().find(|(o, _)| *o == origin)
        {
            natives[pc] = Some(*entry);
        }
    }
}

pub(super) fn resolve_captured_math_natives(
    vm: &Vm,
    program: &ResidualProgram,
    code: &[quench_runtime::bytecode::WideInstruction],
    read_capture: &dyn Fn(u16, u16) -> Option<quench_runtime::value::Value>,
    natives: &mut [Option<(quench_runtime::value::Value, quench_runtime::tier_surface::Native, u32)>],
) {
    use quench_runtime::staged::{CallOperation, Callee, DecodeContext, Operation};
    use quench_runtime::vm::number::math_call;
    let ctx = DecodeContext::of(program);
    for (pc, &insn) in code.iter().enumerate() {
        if natives.get(pc).is_none_or(Option::is_some) {
            continue;
        }
        let Some(Operation::Call(CallOperation::Site(site))) =
            Operation::<u64, ()>::decode_projected(insn, ctx, (|| (), ()), false)
        else {
            continue;
        };
        let Callee::Register(callee_reg) = site.callee else { continue };
        let Some(CalleeOrigin::Capture(depth, slot)) = prior_callee_origin(code, pc, callee_reg) else {
            continue;
        };
        let Some(val) = read_capture(depth, slot) else { continue };
        let Some(native) = vm.native_of(val) else { continue };
        if math_call(native).is_some_and(|c| c.is_row()) {
            natives[pc] = Some((val, native, 0));
        }
    }
}

fn prior_callee_origin(
    code: &[quench_runtime::bytecode::WideInstruction],
    pc: usize,
    target_reg: quench_runtime::bytecode::Register,
) -> Option<CalleeOrigin> {
    use quench_runtime::bytecode::FieldLookup;
    use quench_runtime::staged::Operation;
    let start = pc.saturating_sub(4);
    for back in (start..pc).rev() {
        match Operation::<u64, ()>::of(code[back]) {
            Some(Operation::GetField {
                destination,
                lookup: FieldLookup::Atom { atom, .. },
                ..
            }) if destination == target_reg => return Some(CalleeOrigin::Field(atom)),
            Some(Operation::LoadCapture { destination, depth, slot, root: false })
                if destination == target_reg =>
            {
                return Some(CalleeOrigin::Capture(depth, slot));
            }
            _ => {}
        }
    }
    None
}
