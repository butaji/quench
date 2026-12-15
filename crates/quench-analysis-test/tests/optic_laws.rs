//! The laws of the optics of state (`staged::optic`) on the interpreter's stage: a record's words are live memory, so each law
//! is checked against the bytes `Concrete` reads and writes. get-put, put-get and put-put (the laws `optic` documents) hold
//! for `PlaceLens` and `CellLens`.

use quench_facts::held::{ConstantKind, StoredProof, StoredValue};
use quench_runtime::staged::optic::{CellLens, Lens};
use quench_runtime::staged::sealed::{Held, Place};
use quench_runtime::staged::Concrete;

fn stage() -> Concrete {
    Concrete::new()
}

/// A word under the proof a constant store carries: a scalar, which no record's lifetime bounds.
fn scalar(word: u64) -> StoredValue<u64> {
    StoredValue::with(word, StoredProof::of_constant(ConstantKind::Undefined))
}

/// The address of word `index` of `words`.
fn at(words: &mut [u64], index: usize) -> u64 {
    words[index..].as_mut_ptr() as u64
}

/// The three laws of `lens` on the record at `words`' start, with the parts `a` and `b`, each checked on fresh memory so
/// put-put compares the whole record, not one field.
fn check_laws<L: Lens<Concrete, Whole = u64, Part = u64>>(lens: &L, initial: &[u64], a: u64, b: u64) {
    let mut s = stage();

    // get-put: put(w, get(w)) == w, and the record is unchanged.
    let mut memory = initial.to_vec();
    let whole = at(&mut memory, 0);
    let got = lens.get(&mut s, whole);
    assert_eq!(lens.put(&mut s, whole, scalar(got)), whole);
    assert_eq!(memory, initial, "get-put changed the record");

    // put-get: get(put(w, a)) == a.
    let mut memory = initial.to_vec();
    let whole = at(&mut memory, 0);
    assert_eq!(lens.put(&mut s, whole, scalar(a)), whole);
    assert_eq!(lens.get(&mut s, whole), a, "put-get");

    // put-put: put(put(w, a), b) leaves the record as put(w, b) does.
    let mut twice = initial.to_vec();
    let whole = at(&mut twice, 0);
    lens.put(&mut s, whole, scalar(a));
    lens.put(&mut s, whole, scalar(b));
    let mut once = initial.to_vec();
    let whole = at(&mut once, 0);
    lens.put(&mut s, whole, scalar(b));
    assert_eq!(twice, once, "put-put");
}

#[test]
fn addressed_lens_laws_on_fields_and_elements() {
    // The field is word 2: the words before and after it must survive every law.
    let initial = [11, 22, 33, 44];
    for held in [Held::Word, Held::Optional, Held::Byte, Held::Int32, Held::Float64] {
        let place = Place::word(2, held);
        let (a, b) = if held == Held::Byte { (0, 1) } else { (7, 9) };
        check_laws(&place.field_lens(), &initial, a, b);
        check_laws(&place.element_lens(), &initial, a, b);
    }
}

#[test]
fn field_lens_reads_the_field_word_at_its_place() {
    let mut record = [5u64, 6, 7];
    let whole = at(&mut record, 0);
    assert_eq!(Place::word(1, Held::Word).field_lens().get(&mut stage(), whole), 6);
}

#[test]
fn cell_lens_laws_on_the_parent_chain() {
    // The cell is word 2 of the parent record, one link out from the child whose word 0 names it.
    let mut parent = [0u64, 0, 33, 0];
    let mut child = [0u64; 2];
    child[0] = at(&mut parent, 0);
    let lens = CellLens {
        links: 1,
        place: Place::word(2, Held::Word),
    };
    let mut s = stage();
    let whole = at(&mut child, 0);

    // put-get: the cell is read and written through the chain, the child's own words unchanged.
    lens.put(&mut s, whole, scalar(44));
    assert_eq!(lens.get(&mut s, whole), 44, "put-get");
    assert_eq!(child[1], 0, "the child's own word changed");

    // get-put: writing back what the cell holds leaves the parent as it was.
    let held = lens.get(&mut s, whole);
    assert_eq!(lens.put(&mut s, whole, scalar(held)), whole);
    assert_eq!(parent[2], 44, "get-put changed the cell");
}

#[test]
fn cell_lens_with_no_links_is_the_record_itself() {
    let initial = [1u64, 2, 3];
    check_laws(
        &CellLens {
            links: 0,
            place: Place::word(1, Held::Word),
        },
        &initial,
        8,
        10,
    );
}
