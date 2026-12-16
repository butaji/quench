//! The rows of named field reads and stores through their cache sites.

use super::*;

/// The byte offset of the field cache entry of `site` in the program's table.
fn entry_offset(site: u16) -> u64 {
    u64::from(site) * quench_runtime::vm::NATIVE_FIELD_CACHE_LAYOUT.entry_size as u64
}

/// The folded form of a field read at cache `site`: where the site proves exactly one load that folds
/// (`folded_load`), the receiver it stands on and the value.
fn folded_read(reads: Reads, site: u16) -> Option<(Folded, u64)> {
    let loads = reads?(site);
    let [load] = loads.as_slice() else {
        return None;
    };
    folded_load(load)
}

/// The folded form of `load`: where a prototype on the receiver's chain holds it, whose value the holder holds now
/// (`InheritedConstant`), the receiver it stands on and the value. A change of a value any prototype of the holder's
/// shape holds retires the code (`Body::holders`), as does a layout change of a prototype the read passed
/// (`Body::chains`).
pub fn folded_load(load: &crate::compiled::object_slots::NativeFieldLoad) -> Option<(Folded, u64)> {
    let inherited = load.inherited?;
    let ([(link, value)], Some(chain)) = (inherited.values(), inherited.chains().next()) else {
        return None;
    };
    (!load.function_shape).then_some((
        Folded {
            shape: load.shape()?,
            link: *link,
            holder: load.holder?,
            depth: chain.depth,
        },
        value.to_bits(),
    ))
}

/// The row of a read of a class member `instruction` names on `object`, where its lookup is an atom a class holds.
fn class_member_row(
    known: Known,
    object: Option<Register>,
    instruction: WideInstruction,
) -> Option<Decoded> {
    let Some(FieldLookup::Atom { atom, .. }) = instruction.field_lookup() else {
        return None;
    };
    super::super::declared::class_member_read(known, object, atom, instruction.result_register())
}

/// The row of a named field read of a register (or of the receiver, `this`, which the payload
/// holds) through the site's cache entry, or a nested lookup's two (`FieldSite`: `base.first.second`,
/// with no sink field); a read the prototype holds is folded to its value where the code may hold
/// that (`folded_read`).
fn site_row(known: Known, instruction: WideInstruction) -> Option<Decoded> {
    let (base, first, second) = match instruction.field_lookup()? {
        FieldLookup::Atom {
            base, cache_site, ..
        } => (base, cache_site, None),
        FieldLookup::Site(index) => {
            let site = known
                .program
                .field_sites
                .get(index)
                .filter(|site| site.sink.is_none())?;
            (
                site.base,
                site.first.1,
                site.second.map(|(_, cache_site)| cache_site),
            )
        }
    };
    let object = if base == FieldBase::THIS {
        None
    } else {
        Some(base.register_index()?)
    };
    if let Some(row) = class_member_row(known, object, instruction) {
        return Some(row);
    }
    Some(cached_read(
        known.reads,
        (object, first, second),
        instruction.result_register(),
    ))
}

/// The row that reads cache site `first` (and, chained, `second`) of the object in register `object`, or of the receiver where there is
/// none, into the register `dst`: folded to the prototype's value where the site proves exactly that (`folded_read`).
fn cached_read(
    reads: Reads,
    (object, first, second): (Option<Register>, u16, Option<u16>),
    dst: Register,
) -> Decoded {
    let folded = folded_at(reads, second, first);
    if let (Some(object), None, None) = (object, second, folded)
        && let Some(arms) = read_arms(reads, first)
    {
        return Decoded {
            arms: Some(arms),
            ..Decoded::heap(
                Heap::IcGetHolder,
                Some(dst),
                Some(Source::Register(object)),
                None,
            )
        };
    }
    let heap = read_heap(object, second, folded.is_some());
    let row = Decoded::heap(heap, Some(dst), object.map(Source::Register), None);
    match folded {
        Some((folded, value)) => Decoded {
            hole: value,
            folded: Some(folded),
            ..row
        },
        None => loaded_read(reads, (first, second), heap, row),
    }
}

/// The read of the unfolded slot chain `first` (then `second`) as a `heap` row: its hole, its own slot type, and
/// the inline cache and typed load of a site read.
fn loaded_read(
    reads: Reads,
    (first, second): (u16, Option<u16>),
    heap: Heap,
    row: Decoded,
) -> Decoded {
    let hole = entry_offset(first)
        | second.map_or(0, |second| {
            entry_offset(second) << numeric::site_bits::CHAIN_SECOND_AT
        });
    let load = (heap == Heap::Site)
        .then(|| own_flat_load(reads, first))
        .flatten();
    Decoded {
        hole,
        slot: second
            .is_none()
            .then(|| own_slot_type(reads, first))
            .flatten(),
        ic: load.as_deref().and_then(ic_hole),
        formed: load.as_ref().and_then(|load| load.formed),
        typed: load.as_deref().and_then(typed_slot),
        ..row
    }
}

fn folded_at(reads: Reads, second: Option<u16>, first: u16) -> Option<(Folded, u64)> {
    second
        .is_none()
        .then(|| folded_read(reads, first))
        .flatten()
}

fn read_heap(object: Option<Register>, second: Option<u16>, folded: bool) -> Heap {
    match (object.is_none(), second.is_some(), folded) {
        (false, false, false) => Heap::Site,
        (false, true, _) => Heap::SiteChain,
        (true, false, false) => Heap::ThisSite,
        (true, true, _) => Heap::ThisChain,
        (false, false, true) => Heap::Held,
        (true, false, true) => Heap::ThisHeld,
    }
}

/// The row of a field the loop's entry recorded: its value, which the loop does not write (`Facts::Entry`).
fn recorded_field(region: &LoopRegion, pc: u32, instruction: WideInstruction) -> Option<Decoded> {
    let index = region
        .field_reads
        .get((pc - region.header) as usize)
        .copied()
        .flatten()?;
    let hole = crate::compiled::osr_loop::field_word(region, index) as u64 * SLOT;
    let row = Decoded::heap(Heap::Field, Some(instruction.result_register()), None, None);
    (!region.is_dynamic_field(index) && u32::try_from(hole).is_ok())
        .then_some(Decoded { hole, ..row })
}

/// The row of a field read: an array's `length`, the value a loop's entry recorded, or the site's
/// cache entry (`site_row`), which also answers a loop's read its entry did not record, or that
/// reads through a register the loop redefines.
pub fn field_row(
    region: &LoopRegion,
    facts: Facts,
    known: Known,
    pc: u32,
    instruction: WideInstruction,
) -> Option<Decoded> {
    if let Some(FieldLookup::Atom { atom, base, .. }) = instruction.field_lookup()
        && known.names_length(atom)
    {
        let register = base.register_index()?;
        let (heap, hole) = element_heap(
            region,
            facts,
            register,
            (Heap::Length, |_| Heap::TypedLength),
        );
        let row = Decoded::heap(
            heap,
            Some(instruction.result_register()),
            Some(Source::Register(register)),
            None,
        );
        return Some(Decoded {
            hole: if heap == Heap::TypedLength { hole } else { 0 },
            ..row
        });
    }
    match facts {
        Facts::Entry { writes: false, .. } => {
            recorded_field(region, pc, instruction).or_else(|| site_row(known, instruction))
        }
        Facts::Entry { writes: true, .. } | Facts::Site => site_row(known, instruction),
    }
}

/// The row of a plain named field read of the object in register `object` through cache site `site`, as `cached_read`
/// decodes it from the loads `reads` proves for the site (an inlined callee's read on its receiver register among them).
/// With no loads it is the site row (`Heap::Site`, no `ic`): the entry answers where the object is a direct object the
/// site names; any other read leaves to the interpreter.
pub fn site_read_row(reads: Reads, object: Register, site: u16, dst: Register) -> Decoded {
    cached_read(reads, (Some(object), site, None), dst)
}

/// The row of a named field store of the value in register `value` to the object in register `object` through cache site
/// `site`, with the own slot and the inline-cache row that `reads` proves for the site (`store_facts`).
/// With no loads the entry's own data slot answers where the object has the shape the site names; any other store leaves
/// to the interpreter.
pub fn site_store_row(
    reads: Reads,
    object: Register,
    site: u16,
    atom: Atom,
    value: Register,
) -> Decoded {
    let (slot, ic) = store_facts(reads, site);
    Decoded {
        base: Some(object),
        hole: entry_offset(site),
        atom: Some(atom),
        slot,
        ic,
        ..Decoded::heap(Heap::SiteStore, None, Some(Source::Register(value)), None)
    }
}

/// What `reads` proves of a store through cache `site`: the observed type of its one own slot, and the inline-cache
/// operands a store into a slot that holds Numbers tries first (`Decoded::ic`): a Number takes the immediate gate, which
/// that type admits, any other word the barrier's.
fn store_facts(reads: Reads, site: u16) -> (Option<quench_runtime::typed_ir::Type>, Option<u64>) {
    let ic = own_flat_load(reads, site)
        .filter(|load| stores_number(load.ty))
        .as_deref()
        .and_then(ic_hole);
    (own_slot_type(reads, site), ic)
}

/// Whether a named field store takes no row: a store that may not run in place, a frame return, a
/// write of `this`, or an add (`adds::of`).
fn field_store_refused(known: Known, instruction: WideInstruction) -> bool {
    !known.stores
        || instruction.returns_from_frame()
        || instruction.writes_current_this()
        || adds::of(
            known,
            instruction,
            crate::compiled::decoded(instruction).as_ref(),
        )
        .is_some()
}

/// The row of a named field store to a register's object, or to `this`, through the site's cache
/// entry (`entry::site_store`), where the store may run in place (`Known::stores`).
pub fn field_store_row(known: Known, instruction: WideInstruction) -> Option<Decoded> {
    if field_store_refused(known, instruction) {
        return None;
    }
    let (atom, site, value) = (
        instruction.atom_index(),
        instruction.cache_site_index(),
        instruction.register_a(),
    );
    Some(match instruction.field_store_register() {
        Some(object) => site_store_row(known.reads, object, site, atom, value),
        None => Decoded {
            hole: entry_offset(site),
            atom: Some(atom),
            slot: own_slot_type(known.reads, site),
            ..Decoded::heap(Heap::ThisStore, None, Some(Source::Register(value)), None)
        },
    })
}

/// The rows of a named field store to `this` whose site proves the inline cache of its own slot (`store_facts`): the
/// activation's receiver read into `scratch` (`Heap::This`), then the store to that register (`site_store_row`), so the
/// store takes the inline-cache row a register's store takes. `None` where the store takes no row or its site proves no
/// inline cache: the receiver's own store row (`Heap::ThisStore`) reads it from the activation.
pub fn this_store_rows(
    known: Known,
    instruction: WideInstruction,
    scratch: Register,
) -> Option<[Decoded; 2]> {
    let plain = instruction.result_flags() == 0
        && quench_runtime::staged::Operation::<u64, ()>::is_field_store(instruction)
        && instruction.field_store_register().is_none();
    if !plain || field_store_refused(known, instruction) {
        return None;
    }
    let store = site_store_row(
        known.reads,
        scratch,
        instruction.cache_site_index(),
        instruction.atom_index(),
        instruction.register_a(),
    );
    store.ic?;
    Some([Decoded::heap(Heap::This, Some(scratch), None, None), store])
}

/// Whether an inline-cache store row may write a Number into a slot of observed type `ty`: the
/// slot holds every Number, so the write widens nothing, or it holds Numbers only, where an int32
/// slot takes int32 words alone (`Heap::IcSet { int }`).
fn stores_number(ty: quench_runtime::typed_ir::Type) -> bool {
    // A slot that holds no int32 (no live value yet) admits none: the int32 row's write would widen it.
    quench_runtime::typed_ir::Type::INT32.is_subtype(ty)
        && (quench_runtime::typed_ir::Type::NUMBER.is_subtype(ty)
            || ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER))
}

/// The one own load cache `site` proves: what an
/// inline-cache row (`Heap::IcGet`, `Heap::IcSet`) patches into its code.
fn own_flat_load(
    reads: Reads,
    site: u16,
) -> Option<std::rc::Rc<crate::compiled::object_slots::NativeFieldLoad>> {
    let [load] = <[std::rc::Rc<crate::compiled::object_slots::NativeFieldLoad>; 1]>::try_from(reads?(site)).ok()?;
    // The row reads and writes either storage form, as the record's inline flag says.
    (load.holder.is_none() && load.valid() && load.inherited.is_none() && !load.function_shape)
        .then_some(load)
}

/// The dependency that proves the one own flat entry's slot holds one type a read may keep: a Number type
/// (`NativeFieldLoad::ty` a subtype of Number), whose words are tagged so each is an int word or a double
/// whatever the receiver's storage form, or a direct object family or one exact shape
/// (`Type::is_direct_object_family`), whose words are direct object words (`SlotDependency::ty` names which,
/// so the consumer branches on it, and an exact shape names the shape the loaded object holds).
fn typed_slot(
    load: &crate::compiled::object_slots::NativeFieldLoad,
) -> Option<quench_runtime::code_dependencies::SlotDependency> {
    let kept = load.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER)
        || load.ty.is_direct_object_family();
    kept.then(|| load.slot_dependency()).flatten()
}

/// An inline-cache row's entry operands in one word: the exact shape below 32 bits, the slot's byte
/// offset in the flat run above (`base_region::plan::site_holes` splits them).
fn ic_hole(load: &crate::compiled::object_slots::NativeFieldLoad) -> Option<u64> {
    Some(
        u64::from(load.shape()?)
            | (u64::from(load.slot)
                * quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT.property_value_size as u64)
                << u32::BITS,
    )
}

/// The receivers of a polymorphic read at cache `site` (`ReadArms`), one per load: the value its holder holds where the
/// load folds (`folded_load`), else the slot of the receiver's prototype or its own. A receiver whose prototype is not of
/// the holder's shape (a holder further up the chain) fails its arm's compare and the read leaves, so no chain depth is
/// assumed. A load the chain answers absent, or of a function's shape, has no slot an arm reads, so a site with one gets
/// no arms.
fn read_arms(reads: Reads, site: u16) -> Option<ReadArms> {
    let loads = reads?(site);
    let size = quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT.property_value_size as u64;
    let arms = loads
        .iter()
        .map(|load| {
            if let Some((folded, value)) = folded_load(load) {
                return Some(ReadArm::Folded { folded, value });
            }
            let (shape, offset) = (load.shape()?, u64::from(load.slot) * size);
            (!load.function_shape && !load.absent).then_some(())?;
            match load.holder {
                Some(holder) => Some(ReadArm::Holder {
                    shape,
                    holder,
                    offset,
                }),
                None => load.valid().then_some(ReadArm::Own { shape, offset }),
            }
        })
        .collect::<Option<Vec<ReadArm>>>()?;
    ReadArms::of(&arms)
}

/// The observed type of the own slot cache `site` stores to, where it proves exactly one own load.
fn own_slot_type(reads: Reads, site: u16) -> Option<quench_runtime::typed_ir::Type> {
    own_slot_load(reads, site).map(|load| load.ty)
}

/// The one own load cache `site` proves, whose shape and slot type a store's admission stands on.
fn own_slot_load(
    reads: Reads,
    site: u16,
) -> Option<std::rc::Rc<crate::compiled::object_slots::NativeFieldLoad>> {
    let [load] = <[std::rc::Rc<crate::compiled::object_slots::NativeFieldLoad>; 1]>::try_from(reads?(site)).ok()?;
    (load.holder.is_none() && load.valid()).then_some(load)
}

/// Whether `instruction` is a field store a row makes (`field_store_row`).
pub fn stores_field(known: Known, instruction: WideInstruction) -> bool {
    instruction.result_flags() == 0
        && quench_runtime::staged::meaning_facts::is_set_field_operation(
            crate::compiled::decoded(instruction).as_ref(),
        )
        && field_store_row(known, instruction).is_some()
}
