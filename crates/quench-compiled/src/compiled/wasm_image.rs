//! A Wasm program's functions for its AOT image: each function's stitched rows (`wasm_stitch`, the b-jit's
//! Wasm projection), planned from the module's declared binding types (`Analysis::declared`) rather than an
//! instance's cells. A run-time address the rows name is a symbol: a callee's entry cell is
//! `Symbol::EntryCell`. A row that would name anything else this process holds (a callout, an indirect
//! site's canonical type, a GC descriptor) refuses its function, which then has no image body.
//!
//! Owner: base tier (Wasm rows), image driver (`aot_image::lower`).

use super::*;
use crate::aot_image::Symbol;
use crate::compiled::wasm_callable::settle_set;
use quench_runtime::bitset::BitSet;
/// The bytes an absolute relocation writes: one 64-bit word.
const RELOC_WORD_BYTES: usize = 8;

/// The base of the values an image's World gives for its symbols; symbol `n` is `SYMBOL_WORDS + n`.
/// No hole of a planned row holds one otherwise: register slots, packed slot pairs and lengths stay
/// far below it, and a constant inside the range refuses its function (`constant`).
const SYMBOL_WORDS: u64 = 0xC0DE_5EED_0000_0000;
/// The values past `SYMBOL_WORDS` reserved for symbols.
const SYMBOL_RANGE: u64 = 1 << 32;
/// The World value of what an image cannot name: a row that names it refuses its function.
const UNNAMED: u64 = SYMBOL_WORDS + SYMBOL_RANGE - 1;

/// One function's image rows: its code and, by code offset, the symbol of each absolute word in it.
pub struct WasmImageRows {
    pub code: Vec<u8>,
    pub symbols: Vec<(usize, Symbol)>,
}

/// The memory slot the rows' entry reads, and the rows of every function of Wasm program `id`, under the
/// binding types `declared`: `None` for a
/// function with no plan or no rows. The callable set shrinks until every callable function stitches, as
/// the b-jit's does (`compile_program_with_diagnostics_and_root_mode`).
pub fn rows(
    vm: &Vm,
    id: ProgramId,
    code: &ResidualProgram,
    declared: &[quench_runtime::WasmBindingType],
) -> (Option<u32>, Vec<Option<WasmImageRows>>) {
    let count = code.function_count();
    let analysis = Analysis {
        // A memory an instance may share counts as growing under every function (`wasm_growth`).
        grows_memory: wasm_growth::growing_functions(code, count, true),
        declared: Some(declared),
        ..Analysis::new(vm, id, code, Value::UNDEFINED)
    };
    let (full_plans, memory_slot) =
        analysis.settle_callable(&quench_runtime::bitset::BitSet::from_fn(count, |_| true));
    let plans: Vec<Option<Plan>> = full_plans
        .iter()
        .map(|plan| plan.as_ref().map(Plan::interface))
        .collect();
    let callable = BitSet::from_fn(plans.len(), |index| plans[index].is_some());
    let stitched = settle_set(callable, |callable| {
        stitch_callable(&analysis, &full_plans, (&plans, callable), memory_slot)
    });
    (memory_slot, stitched)
}

/// The rows of every callable function, stitched over the callable set `(plans, callable)`.
fn stitch_callable(
    analysis: &Analysis<'_>,
    full_plans: &[Option<Plan>],
    (plans, callable): (&[Option<Plan>], &BitSet),
    memory_slot: Option<u32>,
) -> Vec<Option<WasmImageRows>> {
    (0..callable.len())
        .map(|index| {
            callable
                .contains(index)
                .then(|| {
                    function_rows(
                        analysis,
                        index,
                        (plans, callable),
                        memory_slot,
                        full_plans[index].as_ref()?,
                    )
                })
                .flatten()
        })
        .collect()
}

/// Function `index`'s rows, specialized under the image's naming (`WasmTierChoice::Image`): only image
/// symbols name its addresses.
fn function_rows(
    analysis: &Analysis<'_>,
    index: usize,
    (plans, callable): (&[Option<Plan>], &BitSet),
    memory_slot: Option<u32>,
    full_plan: &Plan,
) -> Option<WasmImageRows> {
    let symbols = std::cell::RefCell::new(Vec::<Symbol>::new());
    let symbolic = |value: u64| value.wrapping_sub(SYMBOL_WORDS) < SYMBOL_RANGE;
    let callee = |callee: usize| entry_cell_word(callable, &symbols, callee);
    let naming = wasm_world::Naming {
        constant: &|bits| !symbolic(bits),
        callee: &callee,
        indirect: &|_| None,
        // An instance's memory may move when it grows: the image takes no reservation as given.
        memory_stable: false,
        callouts: wasm_world::Callouts::all(UNNAMED),
    };
    let residual = WasmSpecializer {
        index,
        plans,
        full_plan,
        reference_site_ids: &[],
        admitted: wasm_admission()?,
        tier: WasmTierChoice::Image {
            analysis,
            memory_slot,
            naming,
            symbolic: &symbolic,
        },
    }
    .specialize(analysis.code)
    .ok()?;
    image_rows(residual, symbols.into_inner())
}

/// The image rows of a specialized `residual` whose symbols are `symbols`: only a named residual is an image.
fn image_rows(residual: WasmResidual, symbols: Vec<Symbol>) -> Option<WasmImageRows> {
    match residual {
        WasmResidual::Named(code, named) => Some(WasmImageRows {
            code,
            symbols: named_symbols(named, symbols)?,
        }),
        WasmResidual::Compiled(..) | WasmResidual::Rows(_) => None,
    }
}

/// The word of the entry cell of `callee` when it is `callable` here, else `None`.
fn entry_cell_word(
    callable: &BitSet,
    symbols: &std::cell::RefCell<Vec<Symbol>>,
    callee: usize,
) -> Option<u64> {
    callable
        .contains(callee)
        .then(|| intern_symbol(symbols, Symbol::EntryCell(callee as u32)))
}

/// The word of `symbol` in the image's symbol table `symbols`, added at the end where it is new.
fn intern_symbol(symbols: &std::cell::RefCell<Vec<Symbol>>, symbol: Symbol) -> u64 {
    let mut symbols = symbols.borrow_mut();
    let at = symbols
        .iter()
        .position(|known| *known == symbol)
        .unwrap_or_else(|| {
            symbols.push(symbol);
            symbols.len() - 1
        });
    SYMBOL_WORDS + at as u64
}

/// Each named offset with the symbol its word names in `symbols`, or `None` where a word names
/// none.
fn named_symbols(named: Vec<(usize, u64)>, symbols: Vec<Symbol>) -> Option<Vec<(usize, Symbol)>> {
    named
        .into_iter()
        .map(|(offset, value)| {
            symbols
                .get(usize::try_from(value - SYMBOL_WORDS).ok()?)
                .map(|symbol| (offset, *symbol))
        })
        .collect()
}

/// Patches one relocation of a wasm function's `code` with the address of its callee's entry cell, when the
/// callee is callable and has a cell.
fn patch_wasm_relocation(
    image: &crate::aot_image::AotImage,
    relocation: &quench_runtime::vm::native_code::relocatable_code::Relocation,
    (cells, callable): (&[std::cell::Cell<usize>], &BitSet),
    code: &mut [u8],
) -> Option<()> {
    let Some(Symbol::EntryCell(callee)) =
        crate::aot_image::symbols::SymbolTable::decode(image, relocation.namespace, relocation.key)
    else {
        return None;
    };
    if relocation.kind != quench_runtime::vm::native_code::relocatable_code::RelocKind::Abs8
        || !callable.contains(callee as usize)
    {
        return None;
    }
    let word = (cells.get(callee as usize)?.as_ptr() as i64).wrapping_add(relocation.addend) as u64;
    code.get_mut(relocation.offset..relocation.offset + RELOC_WORD_BYTES)?
        .copy_from_slice(&word.to_le_bytes());
    Some(())
}

/// Function `index`'s rows from the image of program `analysis.program`, linked for this instance's compile:
/// each callee's entry cell (`cells`) written where the rows name it. `None` where the image has no rows for
/// it, was planned for another memory slot, or names a callee that is not `callable` here (the live plan may
/// keep fewer functions than the module's declarations did), and the function then stitches as usual.
pub fn linked(
    analysis: &Analysis<'_>,
    index: usize,
    memory_slot: Option<u32>,
    (cells, callable): (&[std::cell::Cell<usize>], &BitSet),
) -> Option<Vec<u8>> {
    let images = analysis
        .vm
        .programs
        .ahead_images(analysis.program, analysis.code)?;
    let image = &images.image;
    let wasm = image
        .wasm
        .as_ref()
        .filter(|wasm| wasm.memory_slot == memory_slot)?;
    let rows = wasm.functions.get(index)?.as_ref()?;
    let mut code = rows.code.to_vec();
    for relocation in rows.relocations.iter() {
        patch_wasm_relocation(image, relocation, (cells, callable), &mut code)?;
    }
    Some(code)
}
