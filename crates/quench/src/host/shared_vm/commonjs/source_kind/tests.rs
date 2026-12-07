use super::*;

#[test]
fn module_words_stand_alone() {
    assert!(!holds_word("module.exports = { awaited: 1 };", "export"));
    assert!(!holds_word("const $import_ = 1;", "import"));
    assert!(holds_word("export const x = 1;", "export"));
    assert!(holds_word("x;\u{a0}import y from 'y';", "import"));
    assert!(holds_word("await", "await"));
}

#[test]
fn texts_without_module_words_are_scripts() {
    let script = quench_runtime::SourceKind::Script;
    let module = quench_runtime::SourceKind::Module;
    assert_eq!(
        detect_text_kind("module.exports = function important() {};"),
        script
    );
    assert_eq!(detect_text_kind("export const x = 1;"), module);
    assert_eq!(detect_text_kind("await Promise.resolve();"), module);
    assert_eq!(detect_text_kind("const awaited = require('x');"), script);
}
