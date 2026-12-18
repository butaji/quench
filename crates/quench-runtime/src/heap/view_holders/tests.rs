use super::record_typed_views;
use crate::code_dependencies::{DependentCode, new_dependency, subscribe_stamps};
use crate::heap::BufferBytes;
use std::rc::Rc;

fn holder() -> (
    Rc<crate::code_dependencies::PublishedCode<()>>,
    Rc<dyn DependentCode>,
) {
    let dependency = new_dependency();
    let code: Rc<dyn DependentCode> = dependency.clone();
    assert!(subscribe_stamps(&[record_typed_views()], &code));
    (dependency, code)
}

#[test]
fn code_holding_views_retires_when_live_bytes_move_or_become_shared() {
    let mut bytes = BufferBytes::from(vec![0; 64]);
    let (resized, _code) = holder();
    bytes.owned_mut().resize(4096, 0);
    assert!(!resized.is_published(), "a resize moves the bytes");
    let (shared, _code) = holder();
    let second = bytes.clone();
    assert!(!shared.is_published(), "a second handle shares the bytes");
    let (unshared, _code) = holder();
    bytes.make_mut()[0] = 1;
    assert!(!unshared.is_published(), "a write copies the shared bytes");
    drop(second);
}

#[test]
fn code_holding_views_stands_while_only_unreachable_bytes_are_freed() {
    let (held, _code) = holder();
    drop(BufferBytes::from(vec![0; 64]));
    let mut bytes = BufferBytes::from(vec![0; 64]);
    bytes.make_mut()[0] = 1;
    assert!(
        held.is_published(),
        "freeing or writing bytes no view shares moves no live view"
    );
}
