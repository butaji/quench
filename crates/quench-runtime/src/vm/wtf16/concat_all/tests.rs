use super::*;

#[test]
fn concatenation_plan_preserves_units_and_merges_adjacent_slices() {
    let source = JsString::from_units(&[0xD800, b'a' as u16, 0xDC00]);
    let mut plan = JsStringBuilder::default();
    plan.append_slice(&source, 0..1);
    plan.append_slice(&source, 1..3);
    assert_eq!(plan.parts.len(), 1);
    plan.append(&source);
    drop(source);
    assert_eq!(
        plan.finish().unwrap().units(),
        &[0xD800, b'a' as u16, 0xDC00, 0xD800, b'a' as u16, 0xDC00]
    );
}
