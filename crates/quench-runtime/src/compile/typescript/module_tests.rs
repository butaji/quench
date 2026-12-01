use crate::Engine;

use crate::Engine;

#[test]
fn typed_module_analysis_does_not_share_javascript_cache_entries() {
    let source = "export type Shape = number; export const value: number = 1;";
    for typed_first in [false, true] {
        let name = if typed_first {
            "typed-first"
        } else {
            "javascript-first"
        };
        for typescript in [typed_first, !typed_first, typed_first] {
            let analysis =
                Engine::static_module_analysis_with(source, name, typescript, |analyze| analyze());
            assert_eq!(analysis.early_error.is_none(), typescript);
            assert_eq!(analysis.plan.is_some(), typescript);
        }
    }
}

#[test]
fn type_only_module_syntax_does_not_make_a_module() {
    for (source, module) in [
        (
            "export interface Café { value: '🙂' }\u{2028}export type Alias = string;\r\nconst value: number = 1;",
            false,
        ),
        (
            "import type { Shape } from './side.mts'; import fs = require('fs'); export = fs;",
            false,
        ),
        ("import { type Shape } from './side.mts';", true),
        ("export { type Shape } from './side.mts';", true),
        ("export const value: number = 1;", true),
    ] {
        assert_eq!(
            Engine::typescript_has_module_syntax(source),
            Some(module),
            "{source}"
        );
    }
    assert!(Engine::typescript_has_module_syntax("export interface {").is_none());
}

#[test]
fn native_module_key_keeps_language_in_its_compile_goal() {
    let source = "export const value: number = 1;";
    let mut compiler = crate::NativeJsCompiler::new(true);
    let javascript = crate::NativeSourceKey::new(
        "same-name",
        &["specialized", crate::STATIC_MODULE_GOAL, source],
    )
    .unwrap();
    let typed = crate::NativeSourceKey::new(
        "same-name",
        &["specialized", crate::STATIC_TYPESCRIPT_MODULE_GOAL, source],
    )
    .unwrap();
    assert!(compiler.compile_source(&javascript).is_err());
    assert!(compiler.compile_source(&typed).is_ok());
}
