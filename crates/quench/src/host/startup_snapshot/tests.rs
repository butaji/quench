use super::*;

#[test]
fn preloaded_builtins_are_public_builtins() {
    for name in PRELOADED_BUILTINS {
        assert!(
            crate::modules::module_shared_vm::BUILTIN_MODULES.contains(name),
            "{name}"
        );
    }
}
