use super::*;

#[test]
fn first_keys_belong_to_the_parent_edge_and_misses_do_not_advance() {
    let mut vm = Vm::new(crate::test_host::TestHost::default());
    let mut b = JsonHeapBuilder::new(&mut vm);
    let mut root = b.layout(None);
    b.key(&mut root, Units::Ascii(b"left"));
    let mut left = b.layout(Some(&root));
    let x = b.key(&mut left, Units::Ascii(b"x"));
    b.key(&mut root, Units::Ascii(b"right"));
    let mut right = b.layout(Some(&root));
    let y = b.key(&mut right, Units::Ascii(b"y"));

    let mut root = b.layout(None);
    assert!(b.expected_key(&mut root, |key| key == b"left").is_some());
    let mut left = b.layout(Some(&root));
    assert_eq!(b.expected_key(&mut left, |key| key == b"y"), None);
    assert_eq!(b.expected_key(&mut left, |key| key == b"x"), Some((x, 1)));
    assert!(b.expected_key(&mut root, |key| key == b"right").is_some());
    let mut right = b.layout(Some(&root));
    assert_eq!(b.expected_key(&mut right, |key| key == b"y"), Some((y, 1)));
    b.key(&mut right, Units::Ascii(b"y"));
    assert_eq!(right.layout, JSON_UNPLANNED);
}
