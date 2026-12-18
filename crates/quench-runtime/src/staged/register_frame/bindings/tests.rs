use super::*;

#[test]
fn only_materialized_words_can_be_compared() {
    let word = Constant::UNDEFINED;
    assert!(word.immediate() == Some(crate::Value::UNDEFINED));
    assert_eq!(word.argument_index(), None);
    assert_eq!(word.string_index(), None);
    for index in [0, u32::MAX] {
        let id = TextId::from_raw(index);
        let text = Constant::text(id);
        assert_eq!(text.string_index(), Some(id));
        assert_eq!(text.argument_index(), None);
        assert!(text.immediate().is_none());
        let argument = Constant::argument(index);
        assert_eq!(argument.argument_index(), Some(index));
        assert_eq!(argument.string_index(), None);
        assert!(argument.immediate().is_none());
    }
}
