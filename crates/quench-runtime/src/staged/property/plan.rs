//! The proved plans a named read or store site runs: `FieldPlan` and `StorePlan` as static data,
//! the arms and joins they hold, and the `PlanSource` a frame answers them from.

use super::super::Form;
use super::super::ic::IcOp;
use super::super::sealed::Place;
use crate::bytecode::{FieldBase, FieldLookup, Register};
use crate::typed_ir::Type;

/// Whose object a read starts from: what a frame keys its proofs of an object by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Owner {
    /// The activation's bound `this`.
    This,
    Register(Register),
    /// A value no register names (a nested lookup's intermediate), which keeps no proof.
    Temporary,
}

impl Owner {
    /// The owner of a field base: `this` or a register; any other base is the tier's own.
    #[inline(always)]
    pub(crate) fn of(base: FieldBase) -> Option<Self> {
        if base == FieldBase::THIS {
            return Some(Self::This);
        }
        base.register_index().map(Self::Register)
    }
}

/// One shape family of a polymorphic read: the sorted exact shapes that take `ops`, which
/// read from the record the shapes already matched.
#[derive(Clone, Copy)]
pub struct Arm<'a> {
    pub shapes: &'a [u32],
    pub ops: &'a [IcOp<'a>],
    /// The exact shape of the prototypes whose values `ops` fold as constants, which a code
    /// dependency holds (`PropertyFrame::hold_prototype`).
    pub holds: Option<u32>,
}

/// Which of the VM's entry lookups a read takes where its plan has no op for the receiver: the
/// VM's polymorphic entries, its hashed entries, a prototype holder's entry, or an inherited
/// entry's chain walk. Each is one frame host call (`PropertyFrame::field_entry`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EntryKind {
    /// The site's inline megamorphic entries, own or of the immediate prototype.
    Polymorphic,
    /// The site's hashed entries past the inline ones (`Vm::polymorphic_field_hit`).
    Hashed,
    /// The site's primary holder entry, for a direct object or any other receiver.
    Holder,
    /// The site's inherited entry, walked past the immediate prototype.
    Inherited,
}

/// What holds an inherited read's receiver to the prototype its constants fold against.
#[derive(Clone, Copy)]
pub enum PrototypeProof {
    /// The holder is subscribed (`PropertyFrame::hold_prototype`): a change of its values retires the
    /// constant, and the read checks the link only through `IcOp::PrototypeConstants`.
    Watched { holder: u32 },
    /// The receiver's prototype link is `expected_link`, checked on each read (`entry::held_constant`)
    /// for a Stable fact a code's live check holds rather than a holder subscription.
    Linked { expected_link: u32 },
}

/// How a `GetField` site reads, as the proof its tier holds of the site.
#[derive(Clone, Copy)]
pub enum FieldPlan<'a> {
    /// The ops of `staged::ic` over the receiver's record: own slot, prototype slot, or a
    /// prototype constant.
    Ops(&'a [IcOp<'a>]),
    /// An own read of the receiver's record by its layout word and slot: the ops
    /// `[GuardLayout(layout), LoadSlot { slot, storage_len: slot + 1, rep: Tagged, .. }]` held by
    /// value, so a frame whose plan is run-time data (a lane record's hint) keeps it in registers
    /// rather than in a list it addresses. `form` is the storage form the site fixed (the layout's
    /// own, `ic::layout_form`), which the read takes as a constant; `None` reads it from the layout.
    Own {
        layout: u32,
        slot: u16,
        form: Option<u32>,
    },
    /// The VM's entry lookup of `kind` for the receiver (`PropertyFrame::field_entry`), with no
    /// op over its record.
    Entry(EntryKind),
    /// `ops` over the receiver's record (its hint) first; where they miss, the VM's entry lookup
    /// of `entry` (`PropertyFrame::entried`).
    Hinted {
        ops: &'a [IcOp<'a>],
        entry: EntryKind,
    },
    /// The first arm whose shape set holds the receiver's exact shape reads; none leaves.
    Arms(&'a [Arm<'a>]),
    /// A receiver of exact `shape` whose prototype holds the values `constants` pair with the
    /// receiver's prototype link; `proof` says what holds that link to the folded holder.
    Inherited {
        shape: u32,
        constants: &'a [(u32, u64)],
        proof: PrototypeProof,
    },
    /// The plan, whose receiver may be a function's record: its own fields answer too, and
    /// no direct object is proved of the receiver.
    Readable(&'a FieldPlan<'a>),
    /// The plan; where it misses, the VM's own read of `atom` through cache `site`.
    Probed {
        fast: &'a FieldPlan<'a>,
        atom: u32,
        site: u16,
    },
    /// The value an earlier read of this owner's field proved, which the frame holds
    /// (`PropertyFrame::known_value`).
    Known,
    /// A nested lookup `a.b.c`: each plan reads from the value the previous one produced.
    Chain(&'a [FieldPlan<'a>]),
    /// The VM's own cached read of `atom` through cache `site`: a dictionary object, a
    /// deeper holder, an accessor, a proxy.
    Host { atom: u32, site: u16 },
    /// The intrinsic geometry getter of `atom` on the receiver, where the frame's VM read proves
    /// it (`PropertyFrame::geometry_read`): a typed view's, DataView's, Map's or Set's geometry.
    /// Its value is a host proof (a cache of the getter's native), so it is a frame callout, not
    /// an op of `staged::ic`, which runs over records.
    Geometry { atom: u32 },
    /// The `length` of a receiver that is no array or string: an arguments object's or a user
    /// function's own data `length`, or a typed view's geometry (`PropertyFrame::length_read`).
    Length,
    /// A private name's read of the frame's record (`PropertyFrame::private_field`): the
    /// object's private field under the name's brand, which no field cache records.
    Private { atom: u32 },
    /// A field of a sealed record (`staged::sealed`, a closed program's class): its place is a Static
    /// fact of the layout, so the read is the one load there, with no shape test.
    Sealed(Place),
}

/// One own data slot a store site proved: objects of exact `shape` keep the field at `slot`.
/// `holds` is `None` where the value stored is of a type the slot's type holds. Otherwise it
/// is the type the row tests the value for before it stores in place, so the slot's
/// representation never widens under the raw write; a value of any other type stores through
/// the VM, which joins the slot's type. `raw_double` marks a slot whose arena word is a raw
/// double (`Representation::Float64`): the store writes the value's binary64 word (`PropertyFrame::stored_number`),
/// never its tagged one, so a Number keeps no integer canonical form on its way in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StoreArm {
    pub(crate) shape: u32,
    pub(crate) slot: u16,
    pub holds: Option<Type>,
    pub(crate) raw_double: bool,
    /// Whether the site left the record's storage form open (`Form::Either`): a raw store
    /// then tests the inline flag at run time, which a proven arena run skips.
    pub(crate) unformed: bool,
    /// Whether `shape` is an ahead image's layout id of a plain arena run (`ImageWord::Layout`):
    /// its guard compares the record's own word, which proves the form, so the store tests none.
    pub layout: bool,
}

impl StoreArm {
    /// The arm for the slot `slot` of objects of `shape`, whose type is `slot_ty`, under a
    /// value of type `fact`. A slot that holds the value's type stores it as is. Otherwise
    /// the arm admits an int32, or for a slot that holds any direct object, that type; `None`
    /// where the slot's type holds no such value, so every store of it goes through the VM.
    pub fn of((shape, slot): (u32, u16), slot_ty: Type, fact: Type) -> Option<Self> {
        if fact.is_subtype(slot_ty) {
            return Some(Self {
                shape,
                slot,
                holds: None,
                raw_double: false,
                unformed: false,
                layout: false,
            });
        }
        let holds = if slot_ty.direct_object_part() == Some(Type::DIRECT_OBJECT_FAMILY) {
            slot_ty
        } else {
            Type::INT32
        };
        holds.is_subtype(slot_ty).then_some(Self {
            shape,
            slot,
            holds: Some(holds),
            raw_double: false,
            unformed: false,
            layout: false,
        })
    }

    /// `StoreArm::of` for a slot whose arena words are raw doubles where `raw_double`: only a
    /// value whose type the slot's holds, a Number, stores in place, as its binary64 word, and
    /// only into a shape whose values its `form` leaves an arena run (a packed slot holds narrow
    /// values, whatever its owner's type); an open form is tested when the store runs.
    pub fn of_rep(
        at: (u32, u16),
        slot_ty: Type,
        fact: Type,
        (raw_double, form): (bool, Form),
    ) -> Option<Self> {
        let arm = Self::of(at, slot_ty, fact)?;
        if !raw_double {
            return Some(arm);
        }
        (arm.holds.is_none() && fact.is_subtype(Type::NUMBER) && form != Form::Packed).then_some(
            Self {
                raw_double: true,
                unformed: form == Form::Either,
                ..arm
            },
        )
    }

    /// This arm guarded by the layout id `shape` names (`layout`), where it stores a tagged word.
    #[inline]
    pub fn as_layout(self) -> Self {
        Self {
            layout: !self.raw_double,
            ..self
        }
    }
}

/// How the VM completes a named store that an in-place arm does not: where no arm holds the
/// receiver's shape, or its value, its barrier or its storage.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StoreJoin {
    /// The VM's own-field store hit, which a failure leaves at the miss edge.
    Host,
    /// The same hit through the site's bound slot first, which the frame addressed before the
    /// run (`PropertyFrame::field_store_bound`).
    Bound,
    /// The VM's adding entries, which complete a store of any shape without leaving; a frame
    /// that uses it holds no object proof past the store.
    Add,
}

/// How a named store site writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StorePlan<'a> {
    /// The first of `arms` whose exact shape the receiver has stores in place where the
    /// value, the barrier and the storage admit it; every other store runs through `join`.
    /// `raw_double` and `tagged` say whether some arm stores a binary64 word, and whether some
    /// arm stores a tagged word; `StorePlan::of` derives both from `arms` once.
    Own {
        arms: &'a [StoreArm],
        join: StoreJoin,
        raw_double: bool,
        tagged: bool,
    },
    /// A receiver whose layout id is `id` (a site's layout hint, `Object::hint_shape`) stores
    /// at `slot` in place: one compare of the record's own word proves its shape, form and
    /// flags, and the form the id's entry names picks the store with no test
    /// (`store::own_store`, hinted). Every other store runs through `join`. The generated
    /// own-store rows build it (`RecordPlan::own_store`).
    Layout { id: u32, slot: u16, join: StoreJoin },
    /// The slot a loop's entry projected for this store, which the frame addresses
    /// (`PropertyFrame::entry_slot_store`).
    Entry,
    /// A store that may add the property or change the shape: the VM's adding entry.
    Add,
    /// A setter, a read-only or dictionary property, a proxy: the VM's store.
    Host,
    /// The VM's store through the slot the entry bound for the site.
    Bound,
    /// A store the record's own hint (`id`, `slot`) proves for a tracked or narrow store
    /// (`narrow`), which `PropertyFrame::field_store_hinted` makes in place; a refusal leaves to
    /// `join` (the VM's own-field store).
    Hinted {
        id: u32,
        slot: u16,
        narrow: bool,
        join: StoreJoin,
    },
    /// A store the record's own hint, the site's polymorphic entries or the proved add completes
    /// (`PropertyFrame::field_store_polymorphic`); a refusal leaves at the miss edge.
    Polymorphic { id: u32, slot: u16 },
    /// A field of a sealed record (`staged::sealed`): one store at its Static place, in the
    /// representation the place names.
    Sealed(Place),
    /// A store the build already made (a Static fact of a closed program, a method a prototype
    /// holds): no code.
    Folded,
}

impl<'a> StorePlan<'a> {
    /// The plan that stores in place by `arms` and otherwise by `join`; by `join` alone with
    /// no arm.
    pub fn of(arms: &'a [StoreArm], join: StoreJoin) -> Self {
        match (arms.is_empty(), join) {
            (false, join) => {
                let (raw_double, tagged) =
                    arms.iter().fold((false, false), |(raw, tagged), arm| {
                        (raw || arm.raw_double, tagged || !arm.raw_double)
                    });
                Self::Own {
                    arms,
                    join,
                    raw_double,
                    tagged,
                }
            }
            (true, StoreJoin::Host) => Self::Host,
            (true, StoreJoin::Bound) => Self::Bound,
            (true, StoreJoin::Add) => Self::Add,
        }
    }
}

/// The plans a frame's tier proved, by site. A frame with none answers `None`, and the
/// operation is left to the host path.
pub trait PlanSource {
    /// The read plan of `lookup`.
    fn field_plan(&self, lookup: FieldLookup) -> Option<FieldPlan<'_>>;
    /// The store plan of cache site `site`.
    fn store_plan(&self, site: u16) -> Option<StorePlan<'_>>;
    /// The two own hops `(guard, slot, form)` of a nested read `a.b.c` the source holds as data (a
    /// lane record's hint and its site's second entry): the guard an exact shape's compare
    /// (`IcOp::GuardShape`), or a layout id's that proves the form too (`IcOp::GuardFormed`); each form
    /// the storage form its site fixed (`Form::Either` where it fixed none); `None` where it holds none.
    #[inline(always)]
    fn nested_hops(&self) -> Option<[(IcOp<'static>, u16, Form); 2]> {
        None
    }
}

impl<P: PlanSource> PlanSource for &P {
    fn field_plan(&self, lookup: FieldLookup) -> Option<FieldPlan<'_>> {
        (**self).field_plan(lookup)
    }
    fn store_plan(&self, site: u16) -> Option<StorePlan<'_>> {
        (**self).store_plan(site)
    }
    #[inline(always)]
    fn nested_hops(&self) -> Option<[(IcOp<'static>, u16, Form); 2]> {
        (**self).nested_hops()
    }
}

/// The plans of a frame that proved none.
#[derive(Clone, Copy, Default)]
pub struct NoPlans;

impl PlanSource for NoPlans {
    fn field_plan(&self, _lookup: FieldLookup) -> Option<FieldPlan<'_>> {
        None
    }
    fn store_plan(&self, _site: u16) -> Option<StorePlan<'_>> {
        None
    }
}
