//! Live-linker part: see `live`.

use super::*;

/// The words the value table holds: one per atom, heap value and shape.
pub(crate) fn value_words(image: &AotImage) -> usize {
    image.atoms.len() + image.heap_values.len() + image.shapes.len()
}

/// The counts of the value table's atoms, heap values and shapes (`Places::value_counts`).
pub(super) fn value_counts(image: &AotImage) -> (usize, usize, usize) {
    (
        image.atoms.len(),
        image.heap_values.len(),
        image.shapes.len(),
    )
}

/// The slot of value `index` (atom, then heap value, then shape) in `places`' table.
pub(super) fn value_slot(places: &Places<'_>, index: u32) -> Option<u64> {
    let (atoms, heap, shapes) = places.value_counts;
    ((index as usize) < atoms + heap + shapes)
        .then(|| places.values + u64::from(index) * std::mem::size_of::<u64>() as u64)
}

/// Fills the value table at `at`: each atom's id, heap value's bits and shape's id, as this VM
/// resolved them, so a linking lowering's `adrp` loads the word it names. A recipe the running
/// program has not made yet keeps `undefined` and is reported, so a body that names it is not
/// placed (`require_placed`) until the program makes it.
pub(super) fn place_values(
    image: &AotImage,
    vm: &mut Vm,
    out: &mut [u8],
    at: usize,
) -> Result<Vec<(u32, u32)>, String> {
    let size = std::mem::size_of::<u64>();
    let table = out
        .get_mut(at..at + value_words(image) * size)
        .ok_or("AOT image block is too small for its values")?;
    let mut words = table.chunks_exact_mut(size);
    for text in &image.atoms {
        words
            .next()
            .expect("the table holds every atom")
            .copy_from_slice(&u64::from(vm.intern_atom(text)).to_le_bytes());
    }
    let mut unresolved = Vec::new();
    place_heap_values(image, vm, &mut words, &mut unresolved);
    place_shapes(image, vm, &mut words, &mut unresolved);
    Ok(unresolved)
}

/// Places each heap value's word in the table, in order; a recipe not yet made is unresolved.
pub(super) fn place_heap_values(
    image: &AotImage,
    vm: &mut Vm,
    words: &mut std::slice::ChunksExactMut<'_, u8>,
    unresolved: &mut Vec<(u32, u32)>,
) {
    for key in 0..image.heap_values.len() as u32 {
        let value =
            symbols::resolve_recipe(Symbol::HeapValue(key), image, vm).unwrap_or_else(|| {
                unresolved.push((
                    super::super::super::compiled::RelocKind::HeapValue as u32,
                    key,
                ));
                quench_runtime::Value::UNDEFINED.to_bits()
            });
        words
            .next()
            .expect("the table holds every heap value")
            .copy_from_slice(&value.to_le_bytes());
    }
}

/// Places each shape's word in the table, in order; a recipe not yet made is unresolved.
pub(super) fn place_shapes(
    image: &AotImage,
    vm: &mut Vm,
    words: &mut std::slice::ChunksExactMut<'_, u8>,
    unresolved: &mut Vec<(u32, u32)>,
) {
    for key in 0..image.shapes.len() as u32 {
        let shape = symbols::resolve_recipe(Symbol::Shape(key), image, vm).unwrap_or_else(|| {
            unresolved.push((super::super::super::compiled::RelocKind::Shape as u32, key));
            0
        });
        words
            .next()
            .expect("the table holds every shape")
            .copy_from_slice(&shape.to_le_bytes());
    }
}

/// The heap values the table at `at` holds, as the bits a linked body loads from it: a root keeps
/// the object itself, not the address of the word that names it.
pub(super) fn placed_heap_values(image: &AotImage, out: &[u8], at: usize) -> Box<[u64]> {
    let size = std::mem::size_of::<u64>();
    let first = at + image.atoms.len() * size;
    (0..image.heap_values.len())
        .map(|key| {
            let word = &out[first + key * size..first + (key + 1) * size];
            u64::from_le_bytes(word.try_into().expect("a value word is eight bytes"))
        })
        .collect()
}
