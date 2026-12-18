use super::*;

#[test]
fn only_receiver_layouts_turn_the_shared_bit_into_a_store() {
    use RowCompletion::*;
    let plain = [Some(Continue), None, None, None];
    for (layout, expected) in [
        (ResultLayout::Register, plain),
        (ResultLayout::RegisterReadWrite, plain),
        (ResultLayout::Returnable, [Some(Continue), Some(Return), None, None]),
        (ResultLayout::NumericReturnable, [Some(Continue), Some(Return), Some(Continue), Some(Return)]),
        (ResultLayout::ReturnableAndThis, [Some(Continue), Some(Return), Some(SetThis), Some(SetThisAndReturn)]),
    ] {
        let masks = [0, RETURN_REGISTER, SET_THIS_REGISTER, RETURN_REGISTER | SET_THIS_REGISTER];
        assert_eq!(masks.map(|mask| layout.completion(mask)), expected);
        assert_eq!(layout.completion(1), None);
    }
}
