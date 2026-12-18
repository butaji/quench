use super::*;
use crate::code_dependencies::{DependentCode, PublishedCode, subscribe_stamps};
use std::rc::Rc;

fn published() -> (Rc<PublishedCode<()>>, Rc<dyn DependentCode>) {
    let code = Rc::new(PublishedCode::new(()));
    let reader: Rc<dyn DependentCode> = code.clone();
    (code, reader)
}

fn subscribe_value(fact: GlobalFact, code: &Rc<dyn DependentCode>) -> bool {
    record_global_value(fact).is_some_and(|stamp| subscribe_stamps(&[stamp], code))
}

fn subscribe_layout(fact: GlobalLayoutFact, code: &Rc<dyn DependentCode>) -> bool {
    record_global_layout(fact).is_some_and(|stamp| subscribe_stamps(&[stamp], code))
}

#[test]
fn a_cell_retires_its_holders_on_write_and_folds_until_its_second_write() {
    let table = new_table();
    let slot = GlobalCell::Slot(3);
    let fact = global_value_fact(table, slot).unwrap();
    let (code, reader) = published();
    assert!(subscribe_value(fact, &reader));
    let (other, other_reader) = published();
    assert!(subscribe_value(
        global_value_fact(table, GlobalCell::Binding(3)).unwrap(),
        &other_reader
    ));
    note_global_write(table, slot);
    assert!(!code.is_published(), "a write retires the cell's holders");
    assert!(
        other.is_published(),
        "a binding of the same index is another cell"
    );
    assert!(
        !subscribe_value(fact, &published().1),
        "a fact taken before the write is stale"
    );
    let once = global_value_fact(table, slot).expect("written once, still folded");
    note_global_write(table, slot);
    assert!(
        global_value_fact(table, slot).is_none(),
        "written twice, read at run time"
    );
    assert!(!subscribe_value(once, &published().1));
}

#[test]
fn a_layout_change_or_shadowing_retires_the_layout_holders_and_stales_older_facts() {
    let table = new_table();
    let fact = global_layout_fact(table).unwrap();
    let (code, reader) = published();
    assert!(subscribe_layout(fact, &reader));
    note_global_layout(table);
    assert!(!code.is_published(), "a layout change retires its holders");
    assert!(
        !subscribe_layout(fact, &published().1),
        "a fact taken before the change is stale"
    );
    let fact = global_layout_fact(table).unwrap();
    let (shadowed, shadowed_reader) = published();
    assert!(subscribe_layout(fact, &shadowed_reader));
    note_global_shadowed(table);
    assert!(
        !shadowed.is_published(),
        "a declaration that may shadow a name retires the layout holders"
    );
    assert!(global_layout_fact(table).is_some_and(|taken| taken != fact));
}

#[test]
fn shadowing_retires_every_slot_holder_but_no_binding_holder() {
    let table = new_table();
    let (slot_code, slot_reader) = published();
    let (binding_code, binding_reader) = published();
    let slot_fact = global_value_fact(table, GlobalCell::Slot(0)).unwrap();
    assert!(subscribe_value(slot_fact, &slot_reader));
    assert!(subscribe_value(
        global_value_fact(table, GlobalCell::Binding(0)).unwrap(),
        &binding_reader
    ));
    note_global_shadowed(table);
    assert!(!slot_code.is_published());
    assert!(binding_code.is_published());
    assert!(
        !subscribe_value(slot_fact, &published().1),
        "the declaration shadows what the slot holds"
    );
    assert!(
        global_value_fact(table, GlobalCell::Slot(0)).is_some(),
        "a declaration writes no slot value"
    );
}
