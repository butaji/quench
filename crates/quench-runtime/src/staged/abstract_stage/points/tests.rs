use super::*;

#[test]
fn record_join_unions_sites_and_intersects_writes() {
    let mut sets = Interner::default();
    let mut inputs = Vec::new();
    for mask in 0..64u32 {
        let mut writes = NO_FIELDS;
        for key in (0..6).rev() {
            if mask & (1 << key) != 0 {
                writes = sets.insert_field(writes, Atom::from_raw(key));
                assert_eq!(sets.insert_field(writes, Atom::from_raw(key)), writes);
            }
        }
        inputs.push(Points {
            set: sets.one(mask),
            form: Form::Record(Some(0), writes),
        });
    }
    for &a in &inputs {
        assert_eq!(sets.join(a, a), a);
        for &b in &inputs {
            let joined = sets.join(a, b);
            assert_eq!(sets.join(b, a), joined);
            let x = sets.members(a.set)[0];
            let y = sets.members(b.set)[0];
            assert_eq!(joined.form, inputs[(x & y) as usize].form);
            let sites = sets.members(joined.set());
            assert_eq!(sites.len(), if x == y { 1 } else { 2 });
            assert_eq!(sites[0], x.min(y));
            assert_eq!(sites.last(), Some(&x.max(y)));
        }
    }
}

#[test]
fn text_alternatives_and_escaped_sites_keep_separate_proofs() {
    let mut sets = Interner::default();
    let text = |i| Points::string(TextId::from_raw(i));
    let pair = sets.join(text(7), text(3));
    let three = sets.join(pair, text(5));
    let other = sets.join(text(5), text(7));
    assert_eq!(sets.join(other, text(3)), three);
    assert_eq!(sets.join(pair, other), three);
    assert_eq!(
        sets.strings(&three).unwrap(),
        &[TextId::from_raw(3), TextId::from_raw(5), TextId::from_raw(7)]
    );
    assert!(sets.members(three.set()).is_empty());
    let value = Points::value(sets.one(3));
    let mixed = sets.join(value, three);
    assert_eq!(mixed.set(), NO_SITES);
    assert_eq!(sets.members(mixed.set), &[3]);
    assert_eq!(sets.strings(&mixed), None);
}
