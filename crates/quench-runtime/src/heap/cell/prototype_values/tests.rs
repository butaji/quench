use super::*;

#[test]
fn prototype_value_readers_retire_on_their_holder_or_a_global_event_on_this_thread() {
    use crate::code_dependencies::{DependentCode, Invalidation, PublishedCode};
    let publish = || {
        let invalidation = Invalidation::default();
        let code = Rc::new(PublishedCode::with_invalidation((), invalidation.clone()));
        (code, invalidation)
    };
    let (holder_code, holder_flag) = publish();
    let (other_code, other_flag) = publish();
    let as_reader = |code: &Rc<PublishedCode<()>>| -> Rc<dyn DependentCode> { code.clone() };
    assert!(deps::subscribe_stamps(
        &[record_prototype_values(ShapeId::from_raw(5))],
        &as_reader(&holder_code)
    ));
    assert!(deps::subscribe_stamps(
        &[record_prototype_values(ShapeId::from_raw(6))],
        &as_reader(&other_code)
    ));
    std::thread::spawn(super::super::advance_prototype_layout_epoch)
        .join()
        .unwrap();
    assert!(
        !holder_flag.is_set() && !other_flag.is_set(),
        "another VM thread retires none of this thread's code"
    );
    retire(ShapeId::from_raw(5));
    assert!(holder_flag.is_set() && !holder_code.is_published());
    assert!(
        !other_flag.is_set(),
        "a write to another holder shape retires nothing else"
    );
    note_layout_change(ShapeId::from_raw(5));
    assert!(
        !other_flag.is_set(),
        "another holder's layout change retires no other reader"
    );
}

#[test]
fn a_global_epoch_retires_every_prototype_value_reader() {
    use crate::code_dependencies::{DependentCode, Invalidation, PublishedCode};
    let invalidation = Invalidation::default();
    let other_code = Rc::new(PublishedCode::with_invalidation((), invalidation.clone()));
    let other_flag = invalidation;
    let as_reader = |code: &Rc<PublishedCode<()>>| -> Rc<dyn DependentCode> { code.clone() };
    assert!(deps::subscribe_stamps(
        &[record_prototype_values(ShapeId::from_raw(6))],
        &as_reader(&other_code)
    ));
    super::super::advance_prototype_layout_epoch();
    assert!(
        other_flag.is_set(),
        "an event every prototype shares retires every prototype value reader"
    );
}

#[test]
fn readers_retire_on_their_holders_layout_change_and_unnamed_chains_on_any() {
    use crate::code_dependencies::PublishedCode;
    let code = Rc::new(PublishedCode::new(()));
    let reader: Rc<dyn crate::code_dependencies::DependentCode> = code.clone();
    assert!(deps::subscribe_stamps(
        &[record_prototype_values(ShapeId::from_raw(9))],
        &reader
    ));
    let unnamed = Rc::new(PublishedCode::new(()));
    let unnamed_reader: Rc<dyn crate::code_dependencies::DependentCode> = unnamed.clone();
    assert!(deps::subscribe_stamps(
        &[record_prototype_layouts()],
        &unnamed_reader
    ));
    note_layout_change(ShapeId::from_raw(10));
    assert!(
        code.is_published(),
        "another prototype's layout change leaves the holder's readers"
    );
    assert!(
        !unnamed.is_published(),
        "code whose chain names no subject retires at any prototype's layout change"
    );
    note_layout_change(ShapeId::from_raw(9));
    assert!(
        !code.is_published(),
        "the holder's own layout change retires its readers"
    );
}
