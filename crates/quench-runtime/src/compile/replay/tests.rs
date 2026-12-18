/// An entry costs a pointer plus its tag however large a record is: a released entry,
/// which most of a large program's are while it compiles, holds nothing else.
#[test]
fn function_entries_hold_records_out_of_line() {
    assert_eq!(size_of::<super::FunctionEntry>(), 2 * size_of::<usize>());
}
