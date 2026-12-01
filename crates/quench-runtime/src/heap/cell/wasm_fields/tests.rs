use super::*;

const LEFT: TableTarget = TableTarget::NULL;
const RIGHT: TableTarget = TableTarget::FOREIGN;
const LINKED: TableTarget = TableTarget {
    signature: CanonicalSignature::NULL,
    entry: 7,
    instance: 9,
    body: 11,
};

fn elements(left: usize) -> WasmTableElements {
    let mut elements = WasmTableElements::filled(left, None, Value::from_bits(1), LEFT).unwrap();
    elements.resize(left + 2, Value::from_bits(2), RIGHT);
    elements
}

fn pairs(elements: &WasmTableElements) -> Vec<(u64, TableTarget)> {
    elements
        .values
        .iter()
        .map(|value| value.to_bits())
        .zip(elements.targets().iter().copied())
        .collect()
}

#[test]
fn a_row_stays_with_its_reference_through_every_write() {
    let mut table = elements(2);
    assert_eq!(table.targets().len(), table.values.len());
    table.fill(1..3, Value::from_bits(3), RIGHT);
    assert_eq!(
        pairs(&table),
        [(1, LEFT), (3, RIGHT), (3, RIGHT), (2, RIGHT)]
    );
    table.copy_within(0..2, 2);
    assert_eq!(
        pairs(&table),
        [(1, LEFT), (3, RIGHT), (1, LEFT), (3, RIGHT)]
    );
    let source = elements(1);
    table.copy_from(0..2, &source, 1..3);
    assert_eq!(
        pairs(&table),
        [(2, RIGHT), (2, RIGHT), (1, LEFT), (3, RIGHT)]
    );
    table.copy_in(2, &[Value::from_bits(4)], &[LINKED]);
    assert_eq!(table.values[2].to_bits(), 4);
    assert_eq!(table.targets()[2], LINKED);
}

#[test]
fn growth_extends_both_arrays_and_counts_both() {
    let mut table = elements(1);
    let before = table.external_bytes();
    assert!(table.try_grow(64, Value::from_bits(5), LEFT));
    assert_eq!(table.targets().len(), 64);
    assert_eq!(table.values.len(), 64);
    assert_eq!(table.targets()[63], LEFT);
    assert!(table.external_bytes() > before);
    assert!(!table.try_grow(usize::MAX, Value::from_bits(5), LEFT));
    assert_eq!(table.targets().len(), table.values.len());
}

#[test]
fn the_published_words_follow_the_rows_through_growth_and_a_clone() {
    let mut table = elements(1);
    let read = |table: &WasmTableElements| {
        let words = table.words();
        (words.base, words.length)
    };
    assert_eq!(read(&table), (table.targets().as_ptr() as usize, 3));
    assert!(table.try_grow(4096, Value::from_bits(5), LEFT));
    assert_eq!(read(&table), (table.targets().as_ptr() as usize, 4096));
    let copy = table.clone();
    assert_eq!(read(&copy), (copy.targets().as_ptr() as usize, 4096));
    assert_ne!(read(&copy).0, read(&table).0);
}

#[test]
fn a_row_is_laid_out_as_compiled_code_reads_it() {
    assert_eq!(TableTarget::SIZE, 24);
    assert_eq!(
        [
            TableTarget::SIGNATURE,
            TableTarget::ENTRY,
            TableTarget::INSTANCE,
            TableTarget::BODY
        ],
        [0, 4, 8, 16]
    );
    assert_eq!([TableWords::BASE, TableWords::LENGTH], [0, 8]);
}
