use super::only_trivia;

#[test]
fn trivia_scanner_accepts_ecmascript_unicode_space_and_rejects_other_text() {
    assert!(only_trivia(
        "\u{FEFF}\u{2003}/* comment */\u{2028}// line comment"
    ));
    assert!(!only_trivia("\u{0085}"));
    assert!(!only_trivia("/* unterminated"));
    assert!(!only_trivia("1"));
}
