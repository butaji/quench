use super::*;

/// A list keeps its registers in order, empty slots hold nothing, and one past the window
/// is not a list.
#[test]
fn a_list_holds_its_registers_in_order_up_to_the_window() {
    let registers = [9_u16, 2, 5].map(Register::from_raw);
    let list = RegisterList::collect(3, |index| registers[index]).expect("three fit");
    assert_eq!(list.registers(), &registers);
    let empty = RegisterList::collect(0, |_| Register::from_raw(1)).expect("none fit");
    assert!(empty.registers().is_empty());
    assert!(RegisterList::collect(ARRAY_LITERAL_WINDOW, |_| Register::from_raw(0)).is_some());
    assert!(RegisterList::collect(ARRAY_LITERAL_WINDOW + 1, |_| Register::from_raw(0)).is_none());
}
