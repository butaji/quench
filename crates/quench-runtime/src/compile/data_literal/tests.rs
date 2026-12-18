use super::*;

#[test]
fn substitution_blanks_each_byte_and_keeps_line_terminators() {
    let text = "x = {\"é\": \"a\u{2028}b\r\nc\u{2029}✓\", \"k\": [1]};";
    let literal = 4..text.len() - 1;
    let expected: String = text[..5]
        .chars()
        .chain(text[5..literal.end - 1].chars().flat_map(|character| {
            let terminator = matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}');
            let blanks = if terminator { 0 } else { character.len_utf8() };
            std::iter::repeat_n(' ', blanks).chain(terminator.then_some(character))
        }))
        .chain(text[literal.end - 1..].chars())
        .collect();
    assert_eq!(substitute(text, literal), expected);
}
