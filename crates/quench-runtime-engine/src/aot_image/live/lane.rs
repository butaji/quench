//! Live-linker part: see `live`.

use super::*;

/// Links `function`'s lane body at `address`, where it will run, writing its code and value table
/// to `out`: its `adrp`/`add` pairs and branches are page- and displacement-relative to that
/// address, so a body linked anywhere else faults or refuses to link. The returned roots are the
/// heap identities the code embeds, which its publication keeps alive.
pub(crate) fn link_lane_at(
    image: &AotImage,
    vm: &mut Vm,
    live: &LiveImage,
    function: u32,
    address: u64,
    out: &mut [u8],
) -> Result<FoldedRoots, String> {
    let lane = image
        .functions
        .get(function as usize)
        .and_then(|function| function.lane.as_ref())
        .ok_or_else(|| "no lane body".to_owned())?;
    let code_len = lane.code.code.len();
    let value_bytes = value_words(image) * std::mem::size_of::<u64>();
    if out.len() < code_len + value_bytes + stub_bytes_in_lane(&lane.code) {
        return Err("lane body is larger than its placement".to_owned());
    }
    let (code_out, veneer_out) = out.split_at_mut(code_len + value_bytes);
    let heap_values = place_lane_values(image, vm, &lane.code, code_out)?;
    let bases: Box<[u64]> = live.bases.iter().map(|base| *base as u64).collect();
    let places = places_of_lane(image, live, &bases, address + code_len as u64);
    let veneers = veneers_at(address + (code_len + value_bytes) as u64, veneer_out);
    let (code, roots) = link_lane_body(
        image,
        vm,
        &lane.code,
        (&places, &heap_values),
        (address, veneers),
    )?;
    code_out[..code_len].copy_from_slice(&code);
    Ok(roots.settled())
}

/// Places a lane body's value table beside its code `out` (the code's `adrp` reaches it), and
/// fails where the body names a value the program has not made yet. Returns the heap values the
/// table holds.
pub(super) fn place_lane_values(
    image: &AotImage,
    vm: &mut Vm,
    code: &RelocatableCode,
    out: &mut [u8],
) -> Result<Box<[u64]>, String> {
    let code_len = code.code.len();
    // The value table follows the code in the same block, so its `adrp` is in range.
    let unresolved = place_values(image, vm, out, code_len)?;
    require_placed(code, &unresolved)?;
    // The symbols resolve to the table's slots, so a heap value's identity is the word it holds.
    Ok(placed_heap_values(image, out, code_len))
}

/// The addresses a lane body's symbols resolve to in the live image `live`, whose value table is
/// at `values`.
pub(super) fn places_of_lane<'a>(
    image: &AotImage,
    live: &'a LiveImage,
    bases: &'a [u64],
    values: u64,
) -> Places<'a> {
    Places {
        bases,
        helpers: live.helpers,
        invalidation: live.invalidation.address(),
        calls: live.calls.records(),
        values,
        value_counts: value_counts(image),
    }
}

/// Links one lane body at `address`, returning its linked code and the heap roots it embeds.
pub(super) fn link_lane_body(
    image: &AotImage,
    vm: &mut Vm,
    code: &RelocatableCode,
    (places, heap_values): (&Places<'_>, &[u64]),
    (address, mut veneers): (u64, Veneers<'_>),
) -> Result<(Vec<u8>, FoldedRoots), String> {
    let mut roots = FoldedRoots::default();
    let mut symbol = None;
    let linked = code
        .link_through(
            address,
            |namespace, key| {
                resolve_lane_symbol(
                    image,
                    vm,
                    places,
                    heap_values,
                    &mut roots,
                    &mut symbol,
                    namespace,
                    key,
                )
            },
            |target| veneers.emit(target),
        )
        .map_err(|error| format!("{error} [{symbol:?}]"))?;
    Ok((linked, roots))
}

/// Resolves one symbol of a lane body, recording the symbol it names in `symbol` and the identity
/// of a heap value it embeds in `roots`.
pub(super) fn resolve_lane_symbol(
    image: &AotImage,
    vm: &mut Vm,
    places: &Places<'_>,
    heap_values: &[u64],
    roots: &mut FoldedRoots,
    symbol: &mut Option<Symbol>,
    namespace: u32,
    key: u32,
) -> Option<u64> {
    *symbol = SymbolTable::decode(image, namespace, key);
    let word = resolve(image, vm, places, namespace, key)?;
    if let Some(Symbol::HeapValue(heap)) = *symbol {
        roots.embed_heap_identity(quench_runtime::Value::from_bits(heap_values[heap as usize]));
    }
    Some(word)
}
