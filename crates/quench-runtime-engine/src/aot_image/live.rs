//! The live linker: an `AotImage` placed in this process's executable memory. Every base and lane
//! body sits in one code block whose layout fixes every address before any code is linked, so a
//! base PC leave resolves to its final address. Every other symbol resolves now: helpers, the
//! image's value table (each atom's id, heap value's bits and shape's id, placed beside the code
//! so an `adrp` reaches it), the invalidation word, and the records of the calls the closed world
//! proves (`BoundCalls`, kept with the code).
//! A function's entry is its lane body where it has one, else its base body.
//!
//! Owner: one pipeline.

use super::bound::BoundCalls;
use super::object::{
    ENTRY_WORDS_PER_FUNCTION, TAIL_CALL_RECORDS, TAIL_FILE_LENGTH, TAIL_HELPERS,
    TAIL_HELPERS_COUNT, TAIL_REGEXPS, TAIL_REGEXPS_COUNT,
};
use super::{
    AotImage,
    base::UNENTERED_PC_OFFSET,
    symbols::{self, Symbol, SymbolTable},
};
use crate::compiled::{CodeMemory, LaneHelper};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_bjit::call_record::CallRecord;
use quench_runtime::bitset::BitSet;
use quench_runtime::code_dependencies::Invalidation;
use quench_runtime::folded_roots::FoldedRoots;
use quench_runtime::vm::Vm;
use quench_runtime::vm::jit_backend::relocatable_code::RelocatableCode;
use std::cell::UnsafeCell;

/// Every body starts at this alignment in the block.
const CODE_ALIGNMENT: usize = 16;

#[path = "live/lane.rs"]
mod lane;
#[path = "live/values.rs"]
mod values;
#[path = "live/veneers.rs"]
mod veneers;

pub(crate) use lane::link_lane_at;
pub(crate) use values::value_words;
use values::*;
pub(crate) use veneers::stub_bytes_in_lane;
use veneers::*;

pub(crate) use quench_runtime::vm::engine_types::LiveImage;

/// Where each body sits in the block (offsets), and the block's length.
struct Layout {
    bases: Box<[usize]>,
    lanes: Box<[Option<usize>]>,
    length: usize,
}

/// The addresses symbols resolve to that the image's own data fixes: each function's base body,
/// the invalidation word, the value table, the call records and the linked helpers
/// (`LiveImage::helpers`).
struct Places<'a> {
    bases: &'a [u64],
    helpers: Option<&'a [usize]>,
    invalidation: usize,
    calls: &'a [UnsafeCell<CallRecord>],
    /// The address of the value table (`Symbol::Atom`, `HeapValue`, `Shape`): one 64-bit word per
    /// atom (its id), heap value (its bits) and shape (its id), placed beside the code so an
    /// `adrp` reaches it and a value relocation can load it.
    values: u64,
    /// How many words that table holds, per section.
    value_counts: (usize, usize, usize),
}

/// Registers the image's RegExp searches: placed from the image where the JIT links it, else
/// linked into the executable (`linked_regexps`).
#[cfg(not(feature = "jit"))]
fn register_regexps(_: &AotImage) {}
#[cfg(feature = "jit")]
fn register_regexps(image: &AotImage) {
    for regexp in &image.regexps {
        if let Some((entry, keep)) = crate::regexp_native::place_ahead(&regexp.code) {
            quench_regexp::backtrack::native::register_ahead(regexp.key.clone(), entry, keep);
        }
    }
}

/// Registers the searches the system linker placed for `image`'s RegExp literals (`object::regexp_data`), in image order.
fn linked_regexps(image: &AotImage, table: &LinkedTable) {
    for (regexp, &address) in image
        .regexps
        .iter()
        .zip(table.regexps)
        .filter(|(_, address)| **address != 0)
    {
        // SAFETY: the linker bound the address to the literal's search, whose signature is `NativeFn` (`regexp_native::ahead_code`).
        let entry = unsafe {
            std::mem::transmute::<usize, quench_regexp::backtrack::native::NativeFn>(address)
        };
        quench_regexp::backtrack::native::register_ahead(
            regexp.key.clone(),
            entry,
            std::rc::Rc::new(()),
        );
    }
}

/// Links `image` into `vm`: its code and value table placed, every symbol resolved.
pub(crate) fn install(image: &AotImage, vm: &mut Vm) -> Result<LiveImage, String> {
    register_regexps(image);
    let layout = layout(image);
    let invalidation = Invalidation::default();
    let calls = BoundCalls::of(image);
    let mut linked = BitSet::new(image.functions.len());
    let value_bytes = value_words(image) * std::mem::size_of::<u64>();
    let code = CodeMemory::assemble(
        layout.length + value_bytes + veneer_bytes(image),
        |pointer, out| {
            fill_code(
                image,
                vm,
                &layout,
                &mut linked,
                (&invalidation, &calls),
                pointer,
                out,
            )
        },
    )?;
    Ok(live_image(code, &layout, &linked, invalidation, calls))
}

/// Links every base and lane body of `image` into the block at `pointer`, whose code is `out`:
/// the code, then the value table, then the veneers.
fn fill_code(
    image: &AotImage,
    vm: &mut Vm,
    layout: &Layout,
    linked: &mut BitSet,
    (invalidation, calls): (&Invalidation, &BoundCalls),
    pointer: *mut u8,
    out: &mut [u8],
) -> Result<(), String> {
    let value_bytes = value_words(image) * std::mem::size_of::<u64>();
    let (code_out, veneer_out) = out.split_at_mut(layout.length + value_bytes);
    let bases: Box<[u64]> = layout
        .bases
        .iter()
        .map(|at| (pointer.addr() + at) as u64)
        .collect();
    let values = pointer.addr() + layout.length;
    let unresolved = place_values(image, vm, code_out, layout.length)?;
    check_bases_placed(image, &unresolved)?;
    let places = image_places(image, &bases, (invalidation, calls), values as u64);
    let mut veneers = veneers_at(values as u64 + value_bytes as u64, veneer_out);
    place(
        image,
        vm,
        layout,
        (pointer.addr(), &places),
        (code_out, linked),
        &unresolved,
        &mut veneers,
    )
}

/// The symbols of an image's own block: its bodies at `bases`, the invalidation word, the call
/// records, and the value table at `values`.
fn image_places<'a>(
    image: &AotImage,
    bases: &'a [u64],
    (invalidation, calls): (&Invalidation, &'a BoundCalls),
    values: u64,
) -> Places<'a> {
    Places {
        bases,
        helpers: None,
        invalidation: invalidation.address(),
        calls: calls.records(),
        values,
        value_counts: value_counts(image),
    }
}

/// A base body names only what the image itself fixes; a lane body may name a heap value the
/// program has not made yet, which `place` leaves unplaced until it is published.
fn check_bases_placed(image: &AotImage, unresolved: &[(u32, u32)]) -> Result<(), String> {
    for function in &image.functions {
        require_placed(&function.base.code, unresolved)?;
    }
    Ok(())
}

/// The live image of the block `code` that `fill_code` placed: the address of each body, and the
/// entry of each function (its lane body where it linked one, else its base body).
fn live_image(
    code: CodeMemory,
    layout: &Layout,
    linked: &BitSet,
    invalidation: Invalidation,
    calls: BoundCalls,
) -> LiveImage {
    let start = code.pointer().addr();
    let bases: Box<[usize]> = layout.bases.iter().map(|at| start + at).collect();
    let lanes: Box<[Option<usize>]> = layout
        .lanes
        .iter()
        .enumerate()
        .map(|(function, lane)| {
            lane.filter(|_| linked.contains(function))
                .map(|at| start + at)
        })
        .collect();
    let entries = bases
        .iter()
        .zip(lanes.iter())
        .map(|(base, lane)| lane.unwrap_or(*base))
        .collect();
    LiveImage {
        _code: Some(code),
        invalidation,
        calls,
        entries,
        bases,
        lanes,
        helpers: None,
    }
}

pub(crate) use quench_runtime::vm::engine_types::LinkedTable;

#[quench_macros::ext(LinkedTableOps1)]
impl LinkedTable {
    /// The table at `table` of an image of `count` functions (`object::entry_table`): the ABI
    /// header, `count` entries, `count` base bodies, then the file's address and length, the call
    /// records' address, the linked helpers' address and count, and the RegExp searches' address and count.
    ///
    /// # Safety
    /// `table` is the aligned entry table symbol of an image of exactly `count` functions, emitted by
    /// this build's object linker, linked unmodified and alive for the process.
    pub(crate) unsafe fn read(table: *const u8, count: usize) -> Result<Self, String> {
        if table.is_null() || !table.addr().is_multiple_of(std::mem::align_of::<usize>()) {
            return Err("native image table is missing or misaligned".into());
        }
        let header = quench_runtime::NATIVE_JS_IMAGE_HEADER_WORDS;
        // SAFETY: the caller's contract supplies the whole table.
        unsafe {
            let words = table.cast::<usize>();
            let entries = std::slice::from_raw_parts(words.add(header), count);
            let bases = std::slice::from_raw_parts(words.add(header + count), count);
            let tail = words.add(header + ENTRY_WORDS_PER_FUNCTION * count);
            let file = std::slice::from_raw_parts(
                tail.read() as *const u8,
                tail.add(TAIL_FILE_LENGTH).read(),
            );
            let helpers = std::slice::from_raw_parts(
                tail.add(TAIL_HELPERS).read() as *const usize,
                tail.add(TAIL_HELPERS_COUNT).read(),
            );
            let regexps = std::slice::from_raw_parts(
                tail.add(TAIL_REGEXPS).read() as *const usize,
                tail.add(TAIL_REGEXPS_COUNT).read(),
            );
            Ok(Self {
                entries,
                bases,
                file,
                calls: tail.add(TAIL_CALL_RECORDS).read() as *mut CallRecord,
                helpers,
                regexps,
            })
        }
    }
}

/// `image` as the system linker placed it (`table`, the entry table it was read from): no code is
/// placed or linked; a lane body a VM publishes is relinked from the image against the placed base
/// bodies and records (`link_lane`).
pub(crate) fn linked(image: &AotImage, table: &LinkedTable) -> Result<LiveImage, String> {
    linked_regexps(image, table);
    let count = image.functions.len();
    if table.entries.len() != count || table.bases.len() != count {
        return Err("native image table does not match its image".into());
    }
    // SAFETY: the table names the image's writable call records, alive for the process (`LinkedTable::read`).
    let calls = unsafe { BoundCalls::linked(image, table.calls) };
    // The object places no lane body (`object::codes`): each is relinked from the image when a VM installs it.
    let lanes = vec![None; count].into_boxed_slice();
    Ok(LiveImage {
        _code: None,
        invalidation: Invalidation::default(),
        calls,
        entries: table.entries.into(),
        bases: table.bases.into(),
        lanes,
        helpers: Some(table.helpers),
    })
}

/// Fails where `code` names a value `unresolved` (`(namespace, key)`) could not fill.
/// A guard of a recipe the program has not made yet is unresolved too: linked now, it would name
/// no shape and refuse every object the program makes later; linked when it is published, it
/// names the shape the program made (`symbols::guarded_shape`).
pub(crate) fn require_placed(
    code: &RelocatableCode,
    unresolved: &[(u32, u32)],
) -> Result<(), String> {
    use super::super::compiled::RelocKind;
    let names = |relocation: &quench_runtime::vm::jit_backend::relocatable_code::Relocation,
                 (namespace, key): (u32, u32)| {
        (relocation.namespace == namespace && relocation.key == key)
            || (namespace == RelocKind::Shape as u32
                && relocation.namespace == RelocKind::GuardShape as u32
                && symbols::guard_recipe(relocation.key) == key)
    };
    match unresolved.iter().copied().find(|&site| {
        code.relocations
            .iter()
            .any(|relocation| names(relocation, site))
    }) {
        Some((namespace, key)) if namespace == super::super::compiled::RelocKind::Shape as u32 => {
            Err(format!("an AOT image shape {key} does not resolve"))
        }
        Some((_, key)) => Err(format!("an AOT image heap value {key} does not resolve")),
        None => Ok(()),
    }
}

/// The offsets of every body, each aligned, and the block's length.
fn layout(image: &AotImage) -> Layout {
    let mut length = 0;
    let mut reserve = |code: &RelocatableCode| {
        let at = length;
        length = (at + code.code.len()).next_multiple_of(CODE_ALIGNMENT);
        at
    };
    let bases = image
        .functions
        .iter()
        .map(|function| reserve(&function.base.code))
        .collect();
    let lanes = image
        .functions
        .iter()
        .map(|function| function.lane.as_ref().map(|lane| reserve(&lane.code)))
        .collect();
    Layout {
        bases,
        lanes,
        length,
    }
}

/// Links every body of `image` into `out`, the block that starts at `start`, its symbols at
/// `places`, and marks in `linked` each lane body that linked. A base body names only symbols the
/// image fixes at load, so one that does not link fails the image; a lane body may name what the
/// program makes as it runs (`HeapValueRecipe::PrototypeOf`, a callee's entry cell), which
/// resolves when it is published (`link_lane_at`), so one that does not link yet is left unplaced.
fn place(
    image: &AotImage,
    vm: &mut Vm,
    layout: &Layout,
    (start, places): (usize, &Places<'_>),
    (out, linked): (&mut [u8], &mut BitSet),
    unresolved: &[(u32, u32)],
    veneers: &mut Veneers<'_>,
) -> Result<(), String> {
    let mut address = |namespace: u32, key: u32| resolve(image, vm, places, namespace, key);
    for (function, body) in image.functions.iter().enumerate() {
        link_into(
            out,
            start,
            layout.bases[function],
            &body.base.code,
            &mut address,
            veneers,
        )?;
        if let (Some(lane), Some(at)) = (&body.lane, layout.lanes[function]) {
            if require_placed(&lane.code, unresolved).is_ok()
                && link_into(out, start, at, &lane.code, &mut address, veneers).is_ok()
            {
                linked.insert(function);
            }
        }
    }
    Ok(())
}

/// Links `code` to run at `start + at` and copies it into `out` at `at`.
fn link_into(
    out: &mut [u8],
    start: usize,
    at: usize,
    code: &RelocatableCode,
    resolve: &mut impl FnMut(u32, u32) -> Option<u64>,
    veneers: &mut Veneers<'_>,
) -> Result<(), String> {
    let linked = code.link_through((start + at) as u64, &mut *resolve, |target| {
        veneers.emit(target)
    })?;
    out.get_mut(at..at + linked.len())
        .ok_or("AOT image block is too small")?
        .copy_from_slice(&linked);
    Ok(())
}

/// The address of symbol `(namespace, key)` in this process, or `None` where it resolves to none yet.
fn resolve(
    image: &AotImage,
    vm: &mut Vm,
    places: &Places<'_>,
    namespace: u32,
    key: u32,
) -> Option<u64> {
    let symbol = SymbolTable::decode(image, namespace, key)?;
    match symbol {
        // The linked image's helpers are the ones its object names, so the linker keeps no other; an image placed in
        // process takes the process's table, which only a build with the JIT holds (`quench compile`, a `.qimg`).
        Symbol::Helper(helper) => helper_address(places, helper),
        Symbol::CallRecord { .. } => places
            .calls
            .get(key as usize)
            .map(|record| record.get().addr() as u64),
        Symbol::Atom(_) | Symbol::HeapValue(_) | Symbol::Shape(_) => {
            value_symbol_address(image, places, symbol)
        }
        Symbol::Invalidation => Some(places.invalidation as u64),
        Symbol::NarrowUpperWords => Some(quench_runtime::value::NarrowLayout::upper_words() as u64),
        Symbol::Attention => Some(quench_runtime::execution_interrupt::attention_address()),
        Symbol::BasePc { function, pc } => base_pc(image, places.bases, function, pc),
        // A guard's shape is the immediate it compares (`object_slots::emit`), resolved in this VM.
        Symbol::GuardShape(_)
        | Symbol::HolderLink(_)
        | Symbol::HolderValue(_)
        | Symbol::GuardLayout(_) => symbols::resolve_recipe(symbol, image, vm),
        Symbol::EntryCell(_)
        | Symbol::Descriptor(_)
        | Symbol::CaptureWords(_)
        | Symbol::ConstantPool(_) => None,
    }
}

/// The address of a value-table symbol (`Symbol::Atom`, `HeapValue`, `Shape`) in `places`'s value table.
fn value_symbol_address(image: &AotImage, places: &Places<'_>, symbol: Symbol) -> Option<u64> {
    match symbol {
        Symbol::Atom(atom) => value_slot(
            places,
            image.atoms.get(atom as usize).map(|_| u32::from(atom))?,
        ),
        Symbol::HeapValue(key) => value_slot(places, u32::from(key) + image.atoms.len() as u32),
        Symbol::Shape(key) => value_slot(
            places,
            u32::from(key) + (image.atoms.len() + image.heap_values.len()) as u32,
        ),
        _ => None,
    }
}

/// The address of helper `helper`: the linked image's helper table, or this process's table where the image is placed in process.
fn helper_address(places: &Places<'_>, helper: u32) -> Option<u64> {
    match places.helpers {
        Some(linked) => linked
            .get(helper as usize)
            .copied()
            .filter(|address| *address != 0)
            .map(|address| address as u64),
        None if cfg!(feature = "jit") => LaneHelper::addresses()
            .get(helper as usize)
            .map(|address| *address as usize as u64),
        None => None,
    }
}

/// The address of record `pc` of function `function`'s base body, if control enters it.
fn base_pc(image: &AotImage, bases: &[u64], function: u32, pc: u32) -> Option<u64> {
    let offset = *image
        .functions
        .get(function as usize)?
        .base
        .pc_offsets
        .get(pc as usize)?;
    if offset == UNENTERED_PC_OFFSET {
        return None;
    }
    bases
        .get(function as usize)
        .map(|base| base + u64::from(offset))
}
