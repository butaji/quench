//! Fact queries must leave the operation and its evidence available to the next consumer.
use super::*;
use crate::bytecode::Atom;

struct Proof(u32);

#[test]
fn receiver_queries_share_a_non_copyable_proof() {
    let destination = Register::from_raw(2);
    for receiver in [None, Some(Register::from_raw(7))] {
        let operation = Operation::<Proof, Proof>::LoadName {
            destination,
            atom: Atom::from_raw(19),
            site: 3,
            receiver,
            proof: Proof(41),
        };
        let read = Some(&operation);
        assert_eq!(is_bare_load_operation(read), receiver.is_none());
        assert_eq!(is_receiver_load_operation(read), receiver.is_some());
        assert!(!is_field_operation(read));
        let Operation::LoadName { proof, .. } = operation else {
            unreachable!();
        };
        assert_eq!(proof.0, 41);
    }
}

#[test]
fn admission_excludes_only_strict_implicit_receiver_stores() {
    for strict in [false, true] {
        for base in [None, Some(Register::from_raw(1))] {
            let store = Operation::<Proof, Proof>::SetField {
                value: Register::from_raw(2),
                base,
                atom: Atom::from_raw(17),
                site: 9,
                strict,
            };
            assert!(is_field_operation(Some(&store)));
            assert!(is_set_field_operation(Some(&store)));
            assert_eq!(
                is_admitted_store_operation(Some(&store)),
                !(strict && base.is_none())
            );
        }
    }
    assert!(!is_admitted_store_operation::<Proof, Proof>(None));
}
