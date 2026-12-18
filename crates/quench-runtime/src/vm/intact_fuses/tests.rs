#[test]
fn iteration_proofs_cover_both_methods_of_each_source() {
    use super::{FuseKey, IntactFuse, IterationSource};
    use crate::code_dependencies::{Found, Fuses};

    let mut seen = [false; IterationSource::COUNT];
    for kind in [IterationSource::Array, IterationSource::Map, IterationSource::Set, IterationSource::String] {
        assert!(!std::mem::replace(&mut seen[kind as usize], true));
        let [iterator, next] = kind.fuses();
        assert_eq!(IntactFuse::SPEC[iterator as usize].0, FuseKey::IteratorSymbol);
        assert_eq!(IntactFuse::SPEC[next as usize].0, FuseKey::Next);
        for (changed, other) in [(iterator, next), (next, iterator)] {
            let mut facts = Fuses::default();
            let holder = crate::Value::TRUE;
            facts.prove(changed, holder, 4, Found::Slot(1));
            facts.prove(other, holder, 4, Found::Slot(2));
            assert_ne!(facts.note_slot_write(4, 1), 0);
            assert_eq!(facts.intact(changed, holder), Some(false));
            assert_eq!(facts.intact(other, holder), Some(true));
        }
    }
    assert!(seen.into_iter().all(|visited| visited));
}
