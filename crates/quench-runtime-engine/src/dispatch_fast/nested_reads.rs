//! dispatch_fast: nested reads.
#![allow(unused_imports)]
use super::*;

/// The bit a formed nested record's slot and base start at in its `mode` word (`nested_mode`).
const NESTED_SLOT_SHIFT: u32 = 32;
const NESTED_BASE_SHIFT: u32 = 48;

/// The intrinsic geometry getter's value of `atom` on `base` (`Vm::typed_array_geometry_read`)
/// for a geometry name (`AtomClass::VIRTUAL_FIELD`); `None` for any other read.
#[inline(always)]
pub(super) fn geometry_read_in_lane(
    vm: &mut Vm,
    base: Value,
    atom: quench_runtime::bytecode::Atom,
) -> Option<Value> {
    if !vm
        .atom_class(atom)
        .contains(quench_runtime::vm::object::AtomClass::VIRTUAL_FIELD)
    {
        return None;
    }
    vm.typed_array_geometry_read(base, atom)
}

/// The `length` of a receiver that is no array or string (`FieldPlan::Length`): an arguments
/// object's or a user function's own data `length`, else a typed view's intrinsic geometry
/// (`Vm::typed_array_geometry_read_inline`); `None` for any other receiver.
#[inline(always)]
pub(super) fn length_read(vm: &mut Vm, receiver: Value) -> Option<Value> {
    let atom = vm.atom_state.length_atom;
    vm.arguments_object_length(receiver)
        .or_else(|| vm.plain_function_length(receiver))
        .or_else(|| vm.typed_array_geometry_read_inline(receiver, atom))
}

pub(super) fn field_site_tier_in_lane(
    vm: &Vm,
    code: &ResidualProgram,
    i: &LaneInstruction,
) -> FieldSiteTier {
    if i.b == quench_runtime::bytecode::FieldBase::NESTED {
        // A step that reads `name` or `length` may prepare prototype lookup
        // (`Vm::reads_function_info`); only an array's own `length` needs no preparing.
        let nested_own = code.field_sites.get(i.imm() as usize).is_some_and(|site| {
            !vm.reads_function_info(site.first.0)
                && site.second.is_none_or(|(atom, _)| {
                    atom == vm.atom_state.length_atom || !vm.reads_function_info(atom)
                })
        });
        if nested_own {
            FieldSiteTier::Nested
        } else {
            FieldSiteTier::General
        }
    } else {
        // The entry tiers come from one cache index (`Vm::field_site_tier`), not one lookup per
        // predicate, since a held or inherited local read classifies its site on every read.
        vm.field_site_tier(i.c)
    }
}

/// A nested `GetField`'s value (`this.a.b`, `r.a.b`), each step one shape compare and one
/// load where it is monomorphic: the first step through the record's own-field hint
/// (`lane_nested_hinted_first`) and the second through its site's primary own entry or an
/// array's or a string's own `length` (`nested_last_step`). A second step past its primary
/// entry is read alone from the first's value (`lane_nested_second_value`), and a first step
/// past the hint takes both steps' polymorphic entries (`lane_nested_polymorphic_value`),
/// which refreshes the hint. `None` leaves the read to the general one. The site reads
/// neither `name` nor another `length` (`lane_field_site_tier`).
///
/// # Safety
/// `cx` is the running lane's context and `i` the nested record at `ip`.
#[inline(always)]
// HAND-WRITTEN [lane handler]
// Why: picks the hinted first step, then the second step or the polymorphic path, deciding the nested read by hand.
// Delete by: a reads query on the staged row (staged/effects.rs) for nested field steps replaces this sequence.
pub(super) unsafe fn lane_nested_value(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Option<Value> {
    // SAFETY: the context's program outlives the lane run; a nested record names its site.
    let code = unsafe { &*(*cx).code };
    let site = unsafe { code.field_sites.get_unchecked(i.imm() as usize) };
    match unsafe { lane_nested_hinted_first(cx, r, i, site) } {
        Some(first) => {
            let vm = unsafe { vm(cx) };
            nested_last_step(vm, code, site, first)
                .or_else(|| lane_nested_second_value(vm, code, site, first))
        }
        None => unsafe { nested_polymorphic_value_in_lane(cx, r, ip) },
    }
}

/// The first step of the nested read `site` of record `i`: the own field its own-field hint
/// (`LaneInstruction::field_hint`) names, which holds the receiver shape that step last met
/// however many its site has seen (a parser's `this` gains a field mid-parse); `None` for a
/// receiver of another shape.
///
/// # Safety
/// `cx` is the running lane's context and `i` a nested record of it naming `site`.
#[inline(always)]
// HAND-WRITTEN [lane handler]
// Why: chooses the base register or fixed this and probes the field hint, deciding the first step by hand.
// Delete by: an edge fact minted at publish for the base of each field site replaces the base choice here.
pub(super) unsafe fn lane_nested_hinted_first(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    site: &quench_runtime::bytecode::FieldSite,
) -> Option<Value> {
    let base = match site.base.register_index() {
        Some(register) => r.get(register),
        None => unsafe { fixed_this_in_lane(cx, r) }?,
    };
    (unsafe { vm(cx) }).record_field_entry_hit(i.field_hint(), base)
}

/// The second field step of the nested read `site` from `first`, the value its hinted first
/// step read, past the step's primary own entry (`nested_last_step`): the megamorphic stub
/// cache, then the step's polymorphic entries (`Vm::megamorphic_field_hit`), as `node.left.type`
/// reads nodes of many shapes behind one receiver's field. The first step is not read again.
/// Out of line, so the hinted probe keeps its registers; `None` for a `length` step or a miss.
#[inline(never)]
// HAND-WRITTEN [lane handler]
// Why: matches the second field site and skips the length atom to pick the second step by hand.
// Delete by: the second step of a nested read should be its own staged fusion row, so this atom test goes away.
pub(super) fn lane_nested_second_value(
    vm: &mut Vm,
    code: &ResidualProgram,
    site: &quench_runtime::bytecode::FieldSite,
    first: Value,
) -> Option<Value> {
    match site.second {
        Some((atom, cache)) if atom != vm.atom_state.length_atom => {
            vm.megamorphic_field_hit(code, first, atom, cache)
        }
        _ => None,
    }
}

/// `lane_nested_value` past the record's hint: each step's site's entries, the primary own
/// one, else the stub cache's and the polymorphic ones, inline or hashed
/// (`Vm::megamorphic_field_entry_hit`), as an AST walk's `node.loc.start` reads nodes of many
/// shapes, and a string's own `length`, as a tokenizer's `this.input.length` reads (`lane_cached_field`); none runs guest code. The own
/// entry that answered the first step becomes the record's hint. Out of line, so the hinted
/// probe keeps its registers; `None` leaves the read to `lane_get_field`.
///
/// # Safety
/// As for `lane_nested_value`.
#[inline(never)]
pub(super) unsafe fn nested_polymorphic_value_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
) -> Option<Value> {
    // SAFETY: the context's program outlives the lane run; a nested record names its site.
    let code = unsafe { &*(*cx).code };
    let site = unsafe { code.field_sites.get_unchecked((*ip).imm() as usize) };
    let base = unsafe { field_base_in_lane(cx, r, site.base) }?;
    let vm = unsafe { vm(cx) };
    let (first, own) = match vm.primary_own_field_hit(code, base, site.first.1) {
        Some(value) => (value, Some(vm.field_cache_entry(site.first.1))),
        None => match vm.megamorphic_field_entry_hit(code, base, site.first.0, site.first.1)? {
            (value, quench_runtime::vm::object::PolymorphicHit::Own(entry)) => (value, Some(entry)),
            (value, _) => (value, None),
        },
    };
    if let Some(entry) = own {
        set_field_hint(ip, entry);
    }
    match site.second {
        None => Some(first),
        Some((atom, _)) if atom == vm.atom_state.length_atom => own_length(vm, first),
        Some((atom, cache)) => vm
            .primary_own_field_hit(code, first, cache)
            .or_else(|| vm.megamorphic_field_hit(code, first, atom, cache)),
    }
}

/// A nested site's read of `base` where both steps hit primary own entries
/// (`lane_nested_value`), which runs no guest code.
#[inline(always)]
pub(crate) fn nested_own_field_hit(
    vm: &mut Vm,
    code: &ResidualProgram,
    site: &quench_runtime::bytecode::FieldSite,
    base: Value,
) -> Option<Value> {
    // Two ordinary field reads are one chain row, which proves the tables once
    // (`Vm::primary_own_chain_hit`); a single read or a `length` step is `nested_last_step`'s.
    let Some((_, second)) = site
        .second
        .filter(|(atom, _)| *atom != vm.atom_state.length_atom)
    else {
        let first = vm.primary_own_field_hit(code, base, site.first.1)?;
        return nested_last_step(vm, code, site, first);
    };
    let value = vm.primary_own_chain_hit(code, base, (site.first.1, second));
    #[cfg(feature = "profile-field-primitives")]
    pair_census(vm, code, (site.first.1, base), value.is_some());
    value
}

/// The census of a nested pair read: its attempt, whether its first step hit (a miss of the chain
/// reads the first step alone to attribute it) and whether both did.
#[cfg(feature = "profile-field-primitives")]
pub(super) fn pair_census(
    vm: &mut Vm,
    code: &ResidualProgram,
    (first, base): (u16, Value),
    hit: bool,
) {
    use quench_runtime::profile::field_primitives::Path;
    vm.core
        .profile
        .field_primitives
        .hit(Path::NestedOwnPairAttempt);
    if hit || vm.primary_own_field_hit(code, base, first).is_some() {
        vm.core
            .profile
            .field_primitives
            .hit(Path::NestedOwnPairFirstHit);
    }
    if hit {
        vm.core.profile.field_primitives.hit(Path::NestedOwnPairHit);
    }
}

/// A nested site's last step from `first`, the first step's value: none, an array's or a
/// string's own `length`, or the second step's primary own entry.
#[inline(always)]
pub(super) fn nested_last_step(
    vm: &mut Vm,
    code: &ResidualProgram,
    site: &quench_runtime::bytecode::FieldSite,
    first: Value,
) -> Option<Value> {
    match site.second {
        None => Some(first),
        Some((atom, _)) if atom == vm.atom_state.length_atom => own_length(vm, first),
        Some((_, cache)) => {
            let value = vm.primary_own_field_hit(code, first, cache);
            #[cfg(feature = "profile-field-primitives")]
            if value.is_some() {
                vm.core
                    .profile
                    .field_primitives
                    .hit(quench_runtime::profile::field_primitives::Path::NestedOwnPairHit);
            }
            value
        }
    }
}

/// The own `length` of an array or a string, which no prototype shadows, as a nested
/// read's last step reads it (`nested_own_field_hit`, `nested_polymorphic_value_in_lane`).
#[inline(always)]
pub(super) fn own_length(vm: &Vm, object: Value) -> Option<Value> {
    // The staged row answers either by the value's tag; a form it leaves is read through the
    // string's units, or the array's record.
    vm.length_value(object)
        .or_else(|| match vm.heap_reads().string(object) {
            Some(text) => Some(Value::length(text.len())),
            None => vm.array_length_field(object, vm.atom_state.length_atom),
        })
}

/// Requickens the nested read at `ip` to the formed instance its two hops' layouts name: the record's hint
/// is the first hop's layout, and the second hop's is the layout of the intermediate object the first step
/// reads (`form_hint`'s, which the site's entry names by shape). A hop of another form, or a hop the
/// record does not hold, leaves the generic row.
///
/// # Safety
/// `cx` is the running lane's context and `i` a nested record of it naming its site, which `lane_nested_value`
/// has just read.
pub(super) unsafe fn requicken_nested(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) {
    // SAFETY: the context's program outlives the lane run; a nested record names its site.
    let code = unsafe { &*(*cx).code };
    let site = unsafe { code.field_sites.get_unchecked(i.imm() as usize) };
    let Some((_, cache)) = site.second else {
        return;
    };
    let Some(first) = (unsafe { lane_nested_hinted_first(cx, r, i, site) }) else {
        return;
    };
    let Some((second_layout, slot)) = nested_hinted_hop(cx, i, cache, first) else {
        return;
    };
    let Some(handler) = (unsafe { formed_nested_handler(cx, r, ip, site.base, second_layout) })
    else {
        return;
    };
    // The formed row reads its second hop and base from the record (`nested_mode`), not from the site
    // and the cache: the hops' guards are the check, so a stale word only misses.
    // SAFETY: as `requicken`; an unfused field record's `mode` is zero and no fusion names it.
    unsafe { (*ip.cast_mut()).mode = nested_mode(second_layout, slot, site.base) };
    requicken(ip, handler);
}

/// The second hop's layout and the slot of the field cache entry `cache`, where the record `i` hints a
/// receiver the entry holds the shape of, and `first` is that receiver's object (`requicken_nested`).
fn nested_hinted_hop(
    cx: *mut LaneContext,
    i: &LaneInstruction,
    cache: u16,
    first: Value,
) -> Option<(u32, u16)> {
    let machine = unsafe { vm(cx) };
    let entry = machine.field_cache_entry(cache);
    let hint = i.field_hint();
    let record = machine.heap_reads().record_object_value(first)?;
    if hint.receiver == quench_runtime::vm::NO_FIELD_RECEIVER
        || entry.holder != quench_runtime::vm::NO_FIELD_HOLDER
        || entry.receiver != record.exact_shape()
    {
        return None;
    }
    Some((record.layout_id(), entry.slot))
}

/// The formed row of the nested read at `ip`, whose base is `base` and whose intermediate object has
/// layout `second_layout`: `None` for a loop header, whose `mode` is the loop's, or a hop of another form.
///
/// # Safety
/// As `requicken_nested`.
unsafe fn formed_nested_handler(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    base: quench_runtime::bytecode::FieldBase,
    second_layout: u32,
) -> Option<Handler> {
    // Each hop's class is its object's layout's (a flat run of tagged words or packed inline values,
    // `nested_hop_class`), whose words the row then reads with no decode (`own_site_decodes`).
    let base = unsafe { field_base_in_lane(cx, r, base) }?;
    let base_record = unsafe { vm(cx) }.heap_reads().record_object_value(base)?;
    let first_class = nested_hop_class(base_record.layout_id())?;
    let second_class = nested_hop_class(second_layout)?;
    // A loop header keeps its site in the record, and a header's `mode` is the loop's: it keeps the generic row.
    if holds_loop_site(ip) {
        return None;
    }
    Some(nested_formed_handler(first_class, second_class))
}

/// The `mode` word of a formed nested record: the intermediate object's layout id (bits 0..32) and its slot
/// (32..48), and the site's base (48..64), which the formed row reads with no site or cache lookup.
pub(super) const fn nested_mode(
    layout: u32,
    slot: u16,
    base: quench_runtime::bytecode::FieldBase,
) -> u64 {
    layout as u64 | (slot as u64) << NESTED_SLOT_SHIFT | (base.0 as u64) << NESTED_BASE_SHIFT
}

/// The second hop and base `nested_mode` packed.
#[inline(always)]
pub(crate) const fn nested_mode_parts(
    mode: u64,
) -> (u32, u16, quench_runtime::bytecode::FieldBase) {
    (
        mode as u32,
        (mode >> NESTED_SLOT_SHIFT) as u16,
        quench_runtime::bytecode::FieldBase((mode >> NESTED_BASE_SHIFT) as u16),
    )
}
