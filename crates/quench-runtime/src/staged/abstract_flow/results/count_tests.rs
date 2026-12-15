use super::{Count, Extra, TextId};

#[test]
fn result_facts_join_independently_of_worklist_order() {
    use Count::*;
    let counts = [
        Pending,
        Zero,
        One,
        Multiple(Some(Extra::Nil)),
        Multiple(Some(Extra::Integer(0))),
        Multiple(Some(Extra::Boolean(false))),
        Multiple(Some(Extra::Text(TextId::new(0)))),
        Multiple(None),
        Dynamic,
    ];
    for a in counts {
        assert_eq!(a.join(Pending), a);
        assert_eq!(a.join(a), a);
        for b in counts {
            assert_eq!(a.join(b), b.join(a));
            for c in counts {
                assert_eq!(a.join(b).join(c), a.join(b.join(c)));
            }
        }
    }
}

#[test]
fn arity_and_extra_value_are_separate_facts() {
    use Count::*;
    assert_eq!(Zero.join(One), Dynamic);
    let nil = Multiple(Some(Extra::Nil));
    assert_eq!(One.join(nil), Dynamic);
    assert_eq!(nil.join(Multiple(Some(Extra::Integer(0)))), Multiple(None));
}
