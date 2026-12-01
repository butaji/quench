//! The guard and layout symbols: the shape and layout a field read or write guard names, read
//! from the image's recipes in the VM that runs it.

use super::*;

/// The bits of a guard key below its recipe (`guard_key`): the access, then the slot.
pub(super) const GUARD_SLOT_BITS: u32 = 12;
/// The bits of a guard key below its access (`GuardAccess`): the slot.
pub(super) const GUARD_ACCESS_SHIFT: u32 = GUARD_SLOT_BITS - GuardAccess::BITS;

/// What the access a shape guard admits needs of its slot (`guarded_shape`): a read reads any
/// tagged word; a store writes in place, with no join of the slot's type, only the values of one
/// class (`StoreArm::of` of the slot typed `GuardAccess::stored`), so its guard resolves only where
/// the slot's type holds every value of that class. A prototype read guards two shapes: its
/// receiver's (`Inherited`), which owns no field of the name, and its holder's (`Holder`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum GuardAccess {
    Read,
    /// A store of an int32.
    StoreInt32,
    /// A store of a direct object or `null`.
    StoreReference,
    /// A store of any tagged word: the slot is admitted to every value (`ahead_images::fields`).
    StoreTagged,
    /// The receiver of a read its prototype answers: the recipe's shape, whatever its slots hold.
    Inherited,
    /// The holder of a prototype read: the shape the object the recipe's `prototype` names has
    /// now, where the slot holds the recipe's one field, the name read, as a plain data field
    /// (`Vm::holder_data_field`). The recipe names no shape of its own: it carries the holder and
    /// the name.
    Holder,
    /// A read of a slot every store of which writes an int32 (`AotFacts::field_type`): the slot is
    /// admitted to int32s, as its stores' guards admit it, and the read takes its words as int32s
    /// under the slot's dependency (`ahead_images::guard_dependencies`), so a store of anything else
    /// retires the code: the type is proven where the slot is written, never at the read.
    ReadInt32,
    /// A read of a slot every store of which writes a direct object or `null`, as `ReadInt32`.
    ReadReference,
}

impl GuardAccess {
    /// The bits of the access in a guard key.
    pub(crate) const BITS: u32 = 3;
    pub(crate) const ALL: [Self; 8] = [
        Self::Read,
        Self::StoreInt32,
        Self::StoreReference,
        Self::StoreTagged,
        Self::Inherited,
        Self::Holder,
        Self::ReadInt32,
        Self::ReadReference,
    ];

    /// The type the slot's type must hold for the access: `None` for a read.
    pub(crate) fn stored(self) -> Option<quench_runtime::typed_ir::Type> {
        use quench_runtime::typed_ir::Type;
        match self {
            Self::Read | Self::Inherited | Self::Holder | Self::ReadInt32 | Self::ReadReference => {
                None
            }
            Self::StoreInt32 => Some(Type::INT32),
            Self::StoreReference => Some(
                Type::DIRECT_OBJECT_FAMILY.join(Type::language(quench_runtime::ValueType::Null)),
            ),
            Self::StoreTagged => Some(Type::ANY),
        }
    }

    /// The type a typed read takes its slot's words as, which the slot's type must be within: `None`
    /// for any other access.
    pub(crate) fn read(self) -> Option<quench_runtime::typed_ir::Type> {
        use quench_runtime::typed_ir::Type;
        match self {
            Self::ReadInt32 => Some(Type::INT32),
            Self::ReadReference => Some(Type::NULLABLE_DIRECT_OBJECT),
            _ => None,
        }
    }

    /// The accesses of a field whose stores all write values of type `ty` (`AotFacts::field_type`):
    /// its reads' and its stores', typed by the one class `ty` is within, or any tagged word.
    pub(crate) fn of_field(ty: quench_runtime::typed_ir::Type) -> (Self, Self) {
        use quench_runtime::typed_ir::Type;
        if ty == Type::NEVER {
            (Self::Read, Self::StoreTagged)
        } else if ty.is_subtype(Type::INT32) {
            (Self::ReadInt32, Self::StoreInt32)
        } else if ty.is_subtype(Type::NULLABLE_DIRECT_OBJECT) {
            (Self::ReadReference, Self::StoreReference)
        } else {
            (Self::Read, Self::StoreTagged)
        }
    }
}

/// The type the guard `key` admits its slot's words as for a typed read (`GuardAccess::read`).
pub(crate) fn guard_read_type(key: u32) -> Option<quench_runtime::typed_ir::Type> {
    GuardAccess::ALL
        .get(((key >> GUARD_ACCESS_SHIFT) & ((1 << GuardAccess::BITS) - 1)) as usize)?
        .read()
}

/// The shape recipe guard key `key` guards a slot of (`guard_key`).
pub(crate) fn guard_recipe(key: u32) -> u32 {
    key >> GUARD_SLOT_BITS
}

/// The key of the guard of `access` of `slot` of shape recipe `recipe`: the recipe above the
/// access and the slot. `None` where either does not fit.
pub(super) fn guard_key(recipe: u32, slot: u16, access: GuardAccess) -> Option<u32> {
    (u32::from(slot) < 1 << GUARD_ACCESS_SHIFT && recipe < 1 << (u32::BITS - GUARD_SLOT_BITS))
        .then_some(
            recipe << GUARD_SLOT_BITS | (access as u32) << GUARD_ACCESS_SHIFT | u32::from(slot),
        )
}

/// The shape guard key `key` names in `vm`, its slot and the type an access of the slot depends on
/// (`Vm::tagged_slot_type`), a store's class joined in: `None` where `vm` builds no such shape,
/// where the slot's words are not tagged values, which the access compiled for
/// (`ahead_images::fields`) does not decode, or for a store's guard where the slot's type does not
/// hold every value the store writes with no join of its type (`GuardAccess::stored`).
pub(crate) fn guarded_shape(
    image: &AotImage,
    vm: &mut Vm,
    key: u32,
) -> Option<(u32, u16, quench_runtime::typed_ir::Type)> {
    let slot = (key & ((1 << GUARD_ACCESS_SHIFT) - 1)) as u16;
    let access = *GuardAccess::ALL
        .get(((key >> GUARD_ACCESS_SHIFT) & ((1 << GuardAccess::BITS) - 1)) as usize)?;
    let recipe = key >> GUARD_SLOT_BITS;
    match access {
        GuardAccess::Holder => return holder_shape(image, vm, recipe, slot),
        // The receiver's shape owns no field of the name it reads (`ahead_images::fields`).
        GuardAccess::Inherited => {
            return shape(image, vm, recipe)
                .map(|shape| (shape, slot, quench_runtime::typed_ir::Type::ANY));
        }
        _ => {}
    }
    let shape = shape(image, vm, recipe);
    trace_guard(key, access, shape, slot, vm);
    let shape = shape?;
    // A store's class joins the slot's type before the store is exposed (`Vm::admit_slot_writes_as`),
    // as a JIT body's writer's domain does: a field the construction made `null` holds objects
    // once the run stores one, which the image's store does in place from its first run. A
    // widening retires the slot's readers; one that would make the words raw refuses below.
    // A typed read admits the class its field's stores write, as their guards do: the slot then holds
    // that class from its first store, and a read resolves only where it holds nothing wider.
    admit_access_class(vm, shape, slot, access);
    let ty = vm.tagged_slot_type(shape, slot)?;
    (access.stored().is_none_or(|stored| stored.is_subtype(ty))
        && access.read().is_none_or(|read| ty.is_subtype(read)))
    .then_some((shape, slot, ty))
}

fn trace_guard(key: u32, access: GuardAccess, shape: Option<u32>, slot: u16, vm: &Vm) {
    if quench_runtime::trace::Channel::AotLanes.on() {
        eprintln!(
            "aot-lanes: guard {key:#x} ({access:?}) resolves to shape {shape:?}, slot {slot} type {:?}",
            shape.map(|shape| vm.tagged_slot_type(shape, slot))
        );
    }
}

fn admit_access_class(vm: &mut Vm, shape: u32, slot: u16, access: GuardAccess) {
    if let Some(stored) = access.stored().or(access.read()) {
        vm.admit_slot_writes_as(shape, usize::from(slot), stored, false);
    }
}

/// The layout id no record has (`Symbol::GuardLayout`): past the layout table's capacity.
pub(super) const NO_LAYOUT: u32 = u32::MAX;
const _: () = assert!(NO_LAYOUT as usize >= quench_runtime::tier_surface::layouts::LAYOUT_CAPACITY);

/// The layout id of the objects of field guard key `key`'s construction (`guarded_shape`): its
/// exact shape, its values a plain arena run, under the link of its recipe's prototype
/// (`ProtoLink::arena_layout`). A construction of more fields than inline storage holds keeps its
/// values in that run, so the id is the class's one representation, and a compare of a record's
/// own word with it proves the shape, the form and the link. `None` where the guard does not
/// resolve, or the recipe is of a construction whose fields may stay inline.
pub(crate) fn guarded_layout(image: &AotImage, vm: &mut Vm, key: u32) -> Option<u32> {
    let (shape, _, _) = guarded_shape(image, vm, key)?;
    let recipe = image.shapes.get((key >> GUARD_SLOT_BITS) as usize)?;
    if recipe.fields.len()
        <= quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT.inline_property_count
    {
        return None;
    }
    let prototype = heap_value(image, vm, recipe.prototype?)?;
    Some(quench_runtime::tier_surface::ProtoLink::of(prototype).arena_layout(shape))
}

/// The holder guard of recipe `recipe` at `slot` (`GuardAccess::Holder`): the shape the object its
/// `prototype` names has now, where that shape holds its one field's name at `slot` as a plain
/// data field of tagged words; `None` otherwise, so the guard resolves to `NO_SHAPE`.
fn holder_shape(
    image: &AotImage,
    vm: &mut Vm,
    recipe: u32,
    slot: u16,
) -> Option<(u32, u16, quench_runtime::typed_ir::Type)> {
    let recipe = image.shapes.get(recipe as usize)?;
    let (Some(holder), [(atom, _)]) = (recipe.prototype, &recipe.fields[..]) else {
        return None;
    };
    let holder = heap_value(image, vm, holder)?;
    let atom = vm.intern_atom(image.atoms.get(*atom as usize)?);
    let found = vm.holder_data_field(holder, atom);
    if quench_runtime::trace::Channel::AotLanes.on() {
        eprintln!("aot-lanes: holder guard of slot {slot} finds {found:?}");
    }
    let (shape, at) = found?;
    let ty = vm.tagged_slot_type(shape, slot)?;
    (at == usize::from(slot)).then_some((shape, slot, ty))
}
