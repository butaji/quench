use super::*;

const INT: OperandKinds = OperandKinds::INT32;

fn variant(kind: Kind, kinds: OperandKinds) -> Variant {
    variant_of(kind, Some(&kinds))
}

#[test]
fn a_site_that_never_declined_takes_the_int32_row() {
    assert_eq!(variant(Kind::Add, OperandKinds::NONE), Variant::Int32);
    assert_eq!(variant(Kind::Add, INT), Variant::Int32);
    assert_eq!(variant_of(Kind::Add, None), Variant::Int32);
}

#[test]
fn a_number_site_takes_the_double_row() {
    assert_eq!(
        variant(Kind::Mul, INT.union(OperandKinds::DOUBLE)),
        Variant::Double
    );
    assert_eq!(
        variant(Kind::Add, INT.union(OperandKinds::WIDENED)),
        Variant::Double
    );
}

#[test]
fn a_string_on_add_takes_the_concatenation_row() {
    assert_eq!(variant(Kind::Add, OperandKinds::STRING), Variant::Concat);
    assert_eq!(
        variant(Kind::Add, INT.union(OperandKinds::STRING)),
        Variant::Concat
    );
}

#[test]
fn other_kinds_take_the_generic_row() {
    assert_eq!(variant(Kind::Sub, OperandKinds::STRING), Variant::Generic);
    assert_eq!(variant(Kind::Add, OperandKinds::OTHER), Variant::Generic);
    assert_eq!(variant(Kind::Lt, OperandKinds::BIGINT), Variant::Generic);
}

/// A site read into a pinned double keeps its Number proof (the dependency the code holds and the row that drops
/// the tag test); an object read into a frame slot keeps its object proof; a read into the other place, a read with
/// no inline-cache row, or code that makes a helper step keeps none.
#[test]
fn a_typed_read_keeps_its_proof_only_where_a_check_drops() {
    let (number, object) = typed_dependency_pair();
    let read = |dst: Register, typed: quench_runtime::code_dependencies::SlotDependency| Decoded {
        ic: Some(7),
        proven: true,
        typed: Some(typed),
        ..Decoded::heap(Heap::Site, Some(dst), Some(Source::Register(2)), None)
    };
    // Web 0 holds a pinned double, web 1 a frame slot; web 2 is the receiver.
    let homes = Homes::of(
        &[],
        &[0],
        vec![0, 1, 2],
        &[Vec::new(), Vec::new(), Vec::new()],
    );
    let mut rows = [
        read(0, number),
        read(1, number),
        read(1, object),
        Decoded {
            ic: None,
            ..read(0, number)
        },
    ];
    keep_typed_reads(&homes, &mut rows);
    assert_typed_rows(&rows);
    let mut calling = [read(0, number), Decoded::step(Step::Helper, None)];
    keep_typed_reads(&homes, &mut calling);
    assert!(
        calling[0].typed.is_none(),
        "a helper step may widen the slot"
    );
}

fn assert_typed_rows(rows: &[Decoded]) {
    assert_eq!(
        rows.iter()
            .map(|row| row.typed.is_some())
            .collect::<Vec<_>>(),
        [true, false, true, false]
    );
}

#[test]
fn only_the_int32_row_speculates() {
    assert!(Variant::Int32.speculates());
    assert!(
        ![Variant::Double, Variant::Concat, Variant::Generic]
            .iter()
            .any(|variant| variant.speculates())
    );
}

fn typed_dependency_pair() -> (
    quench_runtime::code_dependencies::SlotDependency,
    quench_runtime::code_dependencies::SlotDependency,
) {
    let number = quench_runtime::code_dependencies::SlotDependency {
        shape: 7,
        slot: 2,
        ty: Type::NUMBER,
    };
    let object = quench_runtime::code_dependencies::SlotDependency {
        shape: 7,
        slot: 2,
        ty: Type::DIRECT_OBJECT_FAMILY,
    };
    (number, object)
}
