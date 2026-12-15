use super::*;
use kind_types::{BackEdge_, BackEdgeFields, IndexWrite_, Nop_};

struct Evidence(Box<u32>);

type Row = Operation<u32, Evidence>;

fn select<G: KindGroup>(row: Row) -> Result<Evidence, Row> {
    route!(G, row, Nop_, _ => Err(Row::Nop));
    route!(G, row, BackEdge_, BackEdgeFields { proof } => Ok(proof));
    Err(row)
}

#[test]
fn a_miss_preserves_the_same_non_copyable_proof() {
    let proof = Evidence(Box::new(42));
    let original = std::ptr::from_ref(&*proof.0);
    let row = Row::BackEdge { proof };
    let Err(row) = select::<Nop_>(row) else {
        panic!("excluded kind was admitted");
    };
    let Ok(proof) = select::<Any_>(row) else {
        panic!("matching kind was declined");
    };
    assert_eq!(std::ptr::from_ref(&*proof.0), original);
}

#[test]
fn composing_misses_preserves_operands_and_kind() {
    let row = Row::IndexWrite {
        index: 3,
        value: 5,
        proof: Evidence(Box::new(7)),
    };
    let kind = row.kind();
    let Err(row) = select::<Any_>(row) else {
        panic!("wrong variant was admitted");
    };
    assert_eq!(row.kind(), kind);
    let fields = admitted::<IndexWrite_, IndexWrite_, _, _>(row).unwrap();
    assert_eq!((fields.index, fields.value, *fields.proof.0), (3, 5, 7));
}
