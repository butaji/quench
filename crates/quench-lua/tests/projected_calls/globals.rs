//! Check the negative lookup proof against a freshly initialized bare realm.
use super::{LuaHost, compiler, project};
use quench_runtime::{Runtime, ValueType, typed_ir::Type};

const NIL: Type = Type::language(ValueType::Undefined);

fn result(source: &str) -> Type {
    project(source)[0].as_ref().unwrap().returned.ty
}

#[test]
fn installed_bindings_never_fold_to_missing() {
    let mut realm = Runtime::new_bare(LuaHost::new("globals.lua", Vec::new()));
    let empty = compiler::compile_chunk(b"", "globals.lua").unwrap();
    realm.execute_bare(&empty).unwrap();
    let names = realm.global_names();
    assert!(names.iter().any(|name| name == "math"));
    for name in names {
        let read = format!("return _G[{name:?}]");
        assert_ne!(result(&read), NIL, "{name}");
    }
}

#[test]
fn a_missing_binding_is_nil_only_before_a_possible_write() {
    assert_eq!(result("return missing"), NIL);
    assert_eq!(result("local t = _G; return t.missing"), NIL);
    for write in [
        "missing = 7",
        "local t = _G; t.missing = 7",
        "_G[arg[1]] = 7",
        "if arg[1] then missing = 7 end",
    ] {
        assert_ne!(result(&format!("{write}; return missing")), NIL, "{write}");
    }
}
