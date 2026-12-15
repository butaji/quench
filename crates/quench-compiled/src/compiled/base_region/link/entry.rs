use super::*;
use crate::compiled::Refusal;
use crate::compiled::base_region::declared::EntryGuard;
use crate::compiled::base_region::arg_facts::{ArgFact, ArgFacts, ExactShape, direct_object};
use crate::compiled::region_facts::parameter_register;
use quench_rows::guard::{Assumes, Shape, Unassumed};
use quench_runtime::bytecode::Function;
use quench_runtime::vm::engine_types::FrameFacts;
use quench_edge::{LayoutId, ShapeId};

/// An entry row: its stencil and hole values, and where its miss goes. A Number guard's miss is its
/// taken successor; a declared test's (`Heap::Declared`) is its exit 0. Either leaves to the failed entry.
pub struct EntryRow {
    pub stencil: &'static Stencil,
    pub holes: [u64; HOLES],
    declared: bool,
    /// The register a Number guard checks (a Mem slot or a pinned double); `None` for any other row.
    pub number: Option<Register>,
    /// The register an int32 guard checks (a pinned int32 or an int slot); `None` for any other row.
    pub int32: Option<Register>,
    /// The unboxing row a pinned guard runs in the proven-arguments entry (`UNBOX` or `UNBOX_INT`, the guard's tag test left out);
    /// `None` for a slot guard, which writes nothing and that entry skips.
    pub unbox: Option<&'static Stencil>,
}

/// The bit of an int32 guard in a guard mask (`RowEntries::numbers`): a Number guard of parameter `r` sets bit `r`,
/// an int32 guard of `r` bit `INT32_BIT + r`. A register past `INT32_BIT` sets every bit, so no call covers it.
pub const INT32_BIT: u32 = u64::BITS / 2;

impl EntryRow {
    /// Whether the row is a Number or int32 guard, which the proven-arguments entry starts past.
    pub fn guards(&self) -> bool {
        self.number.is_some() || self.int32.is_some()
    }
}

impl EntryRow {
    /// The taken successor of the row: the failed entry's leave, unless its miss is an exit.
    pub fn taken(&self, failed: usize) -> Option<usize> {
        (!self.declared).then_some(failed)
    }

    /// The exits of the row: exit 0 to the failed entry's leave, for a declared test.
    pub fn exits(&self, failed: usize) -> Vec<Target> {
        if self.declared {
            vec![Target::Row(failed)]
        } else {
            Vec::new()
        }
    }
}

/// The bit of a guard of `register` in a guard mask (`INT32_BIT`).
fn guard_bit(register: Register, int32: bool) -> u64 {
    let at = (if int32 { INT32_BIT } else { 0 }) + u32::from(register.raw());
    if register.index() < INT32_BIT as usize {
        1 << at
    } else {
        u64::MAX
    }
}

/// The parameter registers the Number and int32 guards of `entry` check, as a mask (`RowEntries::numbers`).
pub fn guard_mask(entry: &[EntryRow]) -> u64 {
    let numbers = entry
        .iter()
        .filter_map(|row| row.number)
        .map(|register| guard_bit(register, false));
    let int32s = entry
        .iter()
        .filter_map(|row| row.int32)
        .map(|register| guard_bit(register, true));
    numbers.chain(int32s).fold(0, |mask, bit| mask | bit)
}

/// A row of a slot's entry guard (`kind`: `Guard`, or `TagInit` for a dead int slot) into `dst`, its source the frame slot at
/// `offset`; `register` is the orig register it checks. A pinned destination also gets its unboxing row (`Kind::Unbox`, `Kind::UnboxInt`).
fn number_guard(
    kind: Kind,
    dst: Place,
    offset: u64,
    register: Register,
) -> Result<EntryRow, Refusal> {
    let row = |kind| numeric::Row {
        kind,
        dst,
        a: Place::Mem,
        b: Place::Mem,
        speculate: true,
    };
    let unbox = match dst {
        Place::Pin(_) => Some(
            numeric::stencil(row(Kind::UnboxInt)).map_err(|_| Refusal::Unlowered(None))?,
        ),
        Place::PinF(_) => Some(
            numeric::stencil(row(Kind::Unbox)).map_err(|_| Refusal::Unlowered(None))?,
        ),
        Place::Mem | Place::Const | Place::Imm | Place::MemInt => None,
    };
    let int32 = dst.holds_int32();
    let guarded = (kind == Kind::Guard).then_some(register);
    Ok(EntryRow {
        stencil: numeric::stencil(row(kind)).map_err(|_| Refusal::Unlowered(None))?,
        holes: padded_holes(if kind == Kind::TagInit {
            [offset, 0, 0]
        } else {
            [0, offset, 0]
        }),
        declared: false,
        number: guarded.filter(|_| !int32),
        int32: guarded.filter(|_| int32),
        unbox,
    })
}

/// The entry rows: the Number guards first, then the rest (the realm, each entry tag and check). Each pinned register
/// live at the header (or, for a resume stub, at its PC; `entered` are the webs live there) loads its int32, each int
/// slot is checked (or, dead there, tagged), and each other Number register live there is checked, so a loop whose
/// values are no Numbers is never entered. The guards come first so a body's proven-arguments entry starts past them
/// (`EntryRow::number`); the rest only test or write slots no Number guard reads, so their order does not change what
/// they check. The loop receivers' shape checks (`loop_shape_rows`) come before the stores and identities of a body, but
/// lead a loop region's rows, so its proven entry starts past exactly them (`loop_shape_count`).
/// `at` is the row the entry enters at (0 for the body's entry, a stub's PC for a resume stub): a Mem
/// slot's Number guard is emitted only where `layout.entry_reads` says a row reads its entry value. `key` is the argument
/// facts the object tests may drop: the layout's for the body's entry, none for a resume stub, which the interpreter enters.
pub fn entry_rows(
    layout: &Layout,
    entered: &[usize],
    at: usize,
    key: ArgFacts,
) -> Result<Vec<EntryRow>, Refusal> {
    let shapes = loop_shape_rows(layout)?;
    let mut others = realm_row(layout)?;
    others.extend(number_rows(layout, entered, at, &key)?);
    others.extend(guard_object_rows(layout, &key)?);
    let (numbers, rest): (Vec<EntryRow>, Vec<EntryRow>) = others.into_iter().partition(EntryRow::guards);
    let stores = stores_identity_rows(layout)?;
    Ok(match layout.ending {
        Ending::Region => shapes.into_iter().chain(numbers).chain(rest).chain(stores).collect(),
        Ending::Body => numbers.into_iter().chain(rest).chain(shapes).chain(stores).collect(),
    })
}

/// The number of the entry's shape checks (`loop_shape_rows`): one per receiver that is no argument.
pub fn loop_shape_count(layout: &Layout) -> usize {
    layout.shapes.iter().filter(|proto| proto.param.is_none()).count()
}

/// The entry row of the body's realm, where the entry proves one (`Layout::realm`).
fn realm_row(layout: &Layout) -> Result<Vec<EntryRow>, Refusal> {
    let Some(realm) = &layout.realm else {
        return Ok(Vec::new());
    };
    let row = HeapRow {
        heap: Heap::Realm,
        dst: Place::Mem,
        a: Place::Mem,
        b: Place::Mem,
        entry: false,
    };
    Ok(vec![EntryRow {
        stencil: base_rows::stencil(row).map_err(|_| Refusal::Unlowered(None))?,
        holes: padded_holes([0, realm.offset, realm.global]),
        declared: false,
        number: None,
        int32: None,
        unbox: None,
    }])
}

/// The entry rows of the body's Number webs: the pinned int32 and double webs the entry holds, and the frame slots
/// (`number_guard`), and the entered webs the entry reads as guarded.
fn number_rows(
    layout: &Layout,
    entered: &[usize],
    at: usize,
    key: &ArgFacts,
) -> Result<Vec<EntryRow>, Refusal> {
    let mut rows = pin_rows(layout, entered, key)?;
    rows.extend(slot_rows(layout, entered, key)?);
    rows.extend(memory_rows(layout, entered, at, key)?);
    Ok(rows)
}

/// The argument position `register` is a parameter's, where the body's parameter enters in it (`Layout::param_registers`).
fn argument_of(layout: &Layout, register: Register) -> Option<usize> {
    layout.param_registers.iter().position(|param| *param == register)
}

/// Whether the key proves the entry value of `register` a Number (an int32, where `int32`): an argument its callers
/// observed as such, so the entry need not test it (`ArgFacts::guarantees_number`, `ArgFacts::guarantees_int32`).
fn held_by_key(layout: &Layout, key: &ArgFacts, register: Register, int32: bool) -> bool {
    argument_of(layout, register).is_some_and(|k| {
        if int32 {
            key.guarantees_int32(k)
        } else {
            key.guarantees_number(k)
        }
    })
}

/// The entry row of a pinned guard the key proves: its unboxing row alone, which loads the pin without the tag test
/// (`number_guard`'s `unbox`, whose holes the guard row shares).
fn proven_pin_row(dst: Place, offset: u64) -> Result<EntryRow, Refusal> {
    let kind = match dst {
        Place::Pin(_) => Kind::UnboxInt,
        _ => Kind::Unbox,
    };
    let row = numeric::Row {
        kind,
        dst,
        a: Place::Mem,
        b: Place::Mem,
        speculate: true,
    };
    Ok(EntryRow {
        stencil: numeric::stencil(row).map_err(|_| Refusal::Unlowered(None))?,
        holes: padded_holes([0, offset, 0]),
        declared: false,
        number: None,
        int32: None,
        unbox: None,
    })
}

/// The guards of the entered pinned integer and float homes, in pin order.
fn pin_rows(layout: &Layout, entered: &[usize], key: &ArgFacts) -> Result<Vec<EntryRow>, Refusal> {
    let mut rows = Vec::new();
    for (pin, web) in layout
        .homes
        .pins
        .iter()
        .filter(|(_, web)| entered.contains(&web.index()))
    {
        let register = layout.homes.orig[web.index()];
        let dst = Place::Pin(*pin as u8);
        if held_by_key(layout, key, register, true) {
            rows.push(proven_pin_row(dst, home_slot(layout, *web))?);
        } else {
            rows.push(number_guard(Kind::Guard, dst, home_slot(layout, *web), register)?);
        }
    }
    for (pin, web) in layout
        .homes
        .floats
        .iter()
        .filter(|(_, web)| entered.contains(&web.index()))
    {
        let register = layout.homes.orig[web.index()];
        let dst = Place::PinF(*pin as u8);
        if held_by_key(layout, key, register, false) {
            rows.push(proven_pin_row(dst, home_slot(layout, *web))?);
        } else {
            rows.push(number_guard(Kind::Guard, dst, home_slot(layout, *web), register)?);
        }
    }
    Ok(rows)
}

/// The guards, or tag initialisers for the unentered ones, of the body's integer slot homes.
fn slot_rows(layout: &Layout, entered: &[usize], key: &ArgFacts) -> Result<Vec<EntryRow>, Refusal> {
    let mut rows = Vec::new();
    for web in &layout.homes.slots {
        let live = entered.contains(&web.index());
        let register = layout.homes.orig[web.index()];
        // A proven int32 slot writes nothing, and its check is what the key already settles.
        if live && held_by_key(layout, key, register, true) {
            continue;
        }
        rows.push(number_guard(
            if live { Kind::Guard } else { Kind::TagInit },
            Place::MemInt,
            home_slot(layout, *web),
            register,
        )?);
    }
    Ok(rows)
}

/// The guards of the entered memory homes that the body's entry reads check at `at`.
fn memory_rows(
    layout: &Layout,
    entered: &[usize],
    at: usize,
    key: &ArgFacts,
) -> Result<Vec<EntryRow>, Refusal> {
    let mut rows = Vec::new();
    for web in entered.iter().map(|web| Register::from_raw(*web as u16)) {
        let register = layout.homes.orig[web.index()];
        if layout.homes.place(web) == Place::Mem
            && layout
                .entry_reads
                .guards(at, usize::from(layout.homes.orig[web.index()]))
            && !held_by_key(layout, key, register, false)
        {
            rows.push(number_guard(
                Kind::Guard,
                Place::Mem,
                home_slot(layout, web),
                layout.homes.orig[web.index()],
            )?);
        }
    }
    Ok(rows)
}

/// The slot of the home of the register `web`, in the entry's numbering.
fn home_slot(layout: &Layout, web: Register) -> u64 {
    u64::from(layout.homes.orig[web.index()]) * SLOT
}

/// The facts the body's entry assumes of its registers: each shape-checked receiver's exact shape and layout, whether the
/// entry tests it (`loop_shape_rows`) or a caller's key proves it (`ShapeProto::param`); each class-typed receiver's exact
/// shape with its prototype link (`ClassProto`); and each parameter the key proves (`key_facts`). A frame proving them
/// enters past the checks they name (`FrameFacts::satisfies`). No argument's facts are tested by a row: they are the caller's.
pub fn entry_facts(layout: &Layout) -> FrameFacts {
    let shapes = layout.shapes.iter().map(|proto| {
        let shape = ExactShape {
            shape: proto.shape,
            link: None,
            layout: proto.layout,
        };
        (proto.register.raw(), direct_object(Some(shape)))
    });
    let classes = layout.prototypes.iter().map(|proto| {
        let shape = ExactShape {
            shape: proto.shape,
            link: Some(proto.link),
            layout: proto.layout,
        };
        (proto.register.raw(), direct_object(Some(shape)))
    });
    FrameFacts::of(shapes.chain(classes).chain(layout.key.regs.iter().copied()))
}

/// The facts a keyed body's parameters hold at entry: the caller's key fact of each parameter that it proves, at the
/// parameter's register (`parameter_register`).
pub fn key_facts(function: &Function, key: &ArgFacts) -> FrameFacts {
    FrameFacts::of(
        key.args
            .iter()
            .enumerate()
            .filter(|(_, fact)| **fact != ArgFact::UNKNOWN)
            .filter_map(|(index, fact)| Some((parameter_register(function, index)?.raw(), *fact))),
    )
}

/// The declared guards of the body's parameters, then the prototype checks and the shape checks of its argument receivers
/// (the receivers that are no argument are `loop_shape_rows`'). `key` drops each test its arguments' facts guarantee
/// (`ArgFacts::guarantees_languages`, `ArgFacts::guarantees_shape`).
fn guard_object_rows(layout: &Layout, key: &ArgFacts) -> Result<Vec<EntryRow>, Refusal> {
    let mut rows = Vec::new();
    for EntryGuard {
        register,
        languages,
        param,
    } in &layout.guards
    {
        if key.guarantees_languages(*param, *languages) {
            continue;
        }
        rows.push(object_row(
            Heap::Declared,
            [u64::from(register.raw()) * SLOT, u64::from(*languages), 0],
        )?);
    }
    // The entry is where the body's shapes are first checked: no guard before it assumes one, so its tokens are minted here.
    let entry = Assumes::NONE;
    rows.extend(prototype_rows(layout, key)?);
    for proto in layout.shapes.iter().filter(|proto| proto.param.is_some()) {
        let wanted = ExactShape {
            shape: proto.shape,
            link: None,
            layout: proto.layout,
        };
        if guaranteed(key, proto.param, wanted) {
            continue;
        }
        let (heap, compared) = shape_check(proto.shape, proto.layout);
        rows.push(shape_row(
            heap,
            [u64::from(proto.register) * SLOT, compared, 0],
            entry.check::<Shape>(),
        )?);
    }
    Ok(rows)
}

/// The heap check of a shape, and the word it compares: a flat receiver (one with a layout) is checked by its layout id,
/// which names the shape and the flat form too (`guard::shape`); any other by its shape id.
fn shape_check(shape: ShapeId, layout: Option<LayoutId>) -> (Heap, u64) {
    match layout {
        Some(layout) => (Heap::ShapeFlat, u64::from(layout)),
        None => (Heap::Shape, u64::from(shape)),
    }
}

/// Whether the key guarantees the parameter `param` (where a receiver is one) has the `wanted` exact shape.
fn guaranteed(key: &ArgFacts, param: Option<usize>, wanted: ExactShape) -> bool {
    param.is_some_and(|k| key.guarantees_shape(k, wanted))
}

/// The entry rows of the class-typed receivers: each prototype check (`Heap::Prototype`), then the flat form check
/// (`Heap::ShapeFlat`) of an instance the observation found flat (`ClassProto::layout`), which the proofs seed as flat. `key`
/// drops each check its argument's facts guarantee.
fn prototype_rows(layout: &Layout, key: &ArgFacts) -> Result<Vec<EntryRow>, Refusal> {
    let mut rows = Vec::new();
    for proto in &layout.prototypes {
        let offset = u64::from(proto.register) * SLOT;
        let param = Some(proto.param);
        let linked = ExactShape {
            shape: proto.shape,
            link: Some(proto.link),
            layout: None,
        };
        if !guaranteed(key, param, linked) {
            let receiver =
                u64::from(proto.shape) | (u64::from(proto.link) << numeric::site_bits::HELD_LINK_AT);
            rows.push(shape_row(
                Heap::Prototype,
                [offset, receiver, 0],
                Assumes::NONE.check::<Shape>(),
            )?);
        }
        if let Some(form) = proto.layout {
            let flat = ExactShape {
                shape: proto.shape,
                link: None,
                layout: Some(form),
            };
            if !guaranteed(key, param, flat) {
                rows.push(shape_row(
                    Heap::ShapeFlat,
                    [offset, u64::from(form), 0],
                    Assumes::NONE.check::<Shape>(),
                )?);
            }
        }
    }
    Ok(rows)
}

/// The entry shape checks of the loop receivers (`Heap::Shape`, `Heap::ShapeFlat`): the receivers that are no argument
/// (`ShapeProto::param`); an argument's shape is seeded only where its caller guarantees it (`declared::shape_protos`).
fn loop_shape_rows(layout: &Layout) -> Result<Vec<EntryRow>, Refusal> {
    let mut rows = Vec::new();
    // The entry is where the body's shapes are first checked: no guard before it assumes one, so its tokens are minted here.
    let entry = Assumes::NONE;
    for proto in layout.shapes.iter().filter(|proto| proto.param.is_none()) {
        let (heap, compared) = shape_check(proto.shape, proto.layout);
        rows.push(shape_row(
            heap,
            [u64::from(proto.register) * SLOT, compared, 0],
            entry.check::<Shape>(),
        )?);
    }
    Ok(rows)
}

/// The entry row of a shape check (`Heap::Shape`, `Heap::ShapeFlat`): `object_row` of the heap, which only
/// an unassumed shape's token lets a row test (`Assumes::check`), so a check of a shape a residual assumes does not type.
fn shape_row<const N: usize>(
    heap: Heap,
    holes: [u64; N],
    _shape: Unassumed<Shape>,
) -> Result<EntryRow, Refusal> {
    object_row(heap, holes)
}

/// The stores word the body's entry tests, when its stores are admitted, then the captured identities it tests.
fn stores_identity_rows(layout: &Layout) -> Result<Vec<EntryRow>, Refusal> {
    let mut rows = Vec::new();
    if layout.stores {
        rows.push(object_row(Heap::Stores, [0, 0, 0])?);
    }
    for (slot, callee) in &layout.identities {
        rows.push(object_row(
            Heap::CaptureIdentity,
            [u64::from(*slot), u64::from(*slot) * SLOT, *callee],
        )?);
    }
    Ok(rows)
}

/// A declared object test's entry row: a heap row of `heap` over its memory holes `holes`, which leaves to the failed entry.
fn object_row<const N: usize>(heap: Heap, holes: [u64; N]) -> Result<EntryRow, Refusal> {
    let row = HeapRow {
        heap,
        dst: Place::Mem,
        a: Place::Mem,
        b: Place::Mem,
        entry: false,
    };
    Ok(EntryRow {
        stencil: base_rows::stencil(row).map_err(|_| Refusal::Unlowered(None))?,
        holes: padded_holes(holes),
        declared: true,
        number: None,
        int32: None,
        unbox: None,
    })
}
