use super::*;

fn answer(language: u16) -> CheckedParameters {
    let mut checked = CheckedParameters::default();
    checked.insert(0, vec![language].into());
    checked
}

#[test]
fn lookup_finds_the_registered_text_and_not_a_same_length_stranger() {
    let text = "function checkedTextLookup(a) { return a; }";
    let stranger = "function checkedTextLookup(b) { return b; }";
    assert_eq!(text.len(), stranger.len());
    register(text, answer(1));
    assert_eq!(lookup(text).unwrap().get(0), Some(&[1u16][..]));
    assert!(lookup(stranger).is_none());
}

#[test]
fn register_replaces_an_equal_text_and_keeps_a_different_one_of_the_same_length() {
    let text = "function checkedTextReplace(a) { return a; }";
    let other = "function checkedTextReplace(b) { return b; }";
    register(text, answer(1));
    register(other, answer(2));
    register(text, answer(3));
    assert_eq!(lookup(text).unwrap().get(0), Some(&[3u16][..]));
    assert_eq!(lookup(other).unwrap().get(0), Some(&[2u16][..]));
}
