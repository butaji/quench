//! Check the negative lookup proof against a freshly initialized bare realm.
use super::{LuaHost, NIL, compiler, project};
use quench_runtime::{Runtime, typed_ir::{Lattice, Type}};

#[path = "globals/numbers.rs"]
mod numbers;

#[path = "globals/dead_work.rs"]
mod dead_work;

fn result(source: &str) -> Type {
    project(source)[0].as_ref().unwrap().returned.ty
}

#[test]
fn an_entry_shares_its_program_until_the_realm_is_replaced() {
    use std::rc::Rc;

    let mut realm = Runtime::new_bare(LuaHost::new("entry.lua", Vec::new()));
    let first = Rc::new(compiler::compile_chunk(b"x = 42", "entry.lua").unwrap());
    realm.execute_bare(Rc::clone(&first)).unwrap();
    assert!(Rc::strong_count(&first) > 1);

    let next = compiler::compile_chunk(b"assert(x == nil)", "next.lua").unwrap();
    realm.execute_bare(&next).unwrap();
    assert_eq!(Rc::strong_count(&first), 1);
    realm.execute_bare(next).unwrap();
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

#[test]
fn missing_parent_fields_preserve_optional_own_values() {
    let prefix = "local p = {}
        local t = setmetatable({ next = nil }, { __index = p })
        if arg[1] then t.next = t end";
    let optional = Type::language(quench_runtime::ValueType::Object).join(NIL);
    assert_eq!(result(&format!("{prefix} return t.next")), optional);
    assert_eq!(result(&format!("{prefix} return t.other")), NIL);
    for write in ["p.next = 7", "p[arg[2]] = 7", "if arg[2] then p.next = 7 end"] {
        assert_ne!(result(&format!("{prefix} {write} return t.next")), optional, "{write}");
    }
}

#[test]
fn parent_writes_revisit_an_earlier_lookup_in_a_callee() {
    let source = "local p = {}
        local t = setmetatable({}, { __index = p })
        local function read() return t.n end
        local before = read()
        p.n = 7
        return read()";
    assert_ne!(result(source), NIL);
}

#[test]
fn only_proven_nil_fields_leave_a_table_empty() {
    use super::{Effect, effects};
    for (fields, empty) in [
        ("n = nil", true),
        ("x = nil, y = nil", true),
        ("x = nil, y = nil, z = nil", true),
        ("x = false, y = nil", false),
        ("x = nil, y = 0, z = nil", false),
        ("x = arg[1]", false),
    ] {
        let bodies = project(&format!("local t = {{ {fields} }} return t"));
        let entry = bodies[0].as_ref().unwrap();
        let folded = effects(entry).any(|effect| matches!(effect, Effect::EmptyRecord(_)));
        assert_eq!(folded, empty, "{fields}");
    }
}

#[test]
fn receiver_fields_survive_a_second_call_to_the_same_factory() {
    let source = "local function make(key)
        local t = {}
        t.name = key
        return t
    end
    local first = make('a')
    local second = make('b')
    return first.name";
    assert_eq!(result(source), Type::language(quench_runtime::ValueType::String));
}


#[test]
fn an_observable_missing_arm_keeps_the_optional_value() {
    use super::{Effect, effects};

    for source in [
        "return tonumber(arg[1]) or f()",
        "return tonumber(arg[1]) or 1.5",
        "return tonumber(arg[1]) and 1",
        "local n = tonumber(arg[1]) return n or 1, n",
    ] {
        let bodies = project(source);
        let entry = bodies[0].as_ref().unwrap();
        assert!(!effects(entry).any(|effect| matches!(effect, Effect::NumberOr { .. })), "{source}");
    }
}

#[test]
fn only_unobserved_literal_cells_can_disappear() {
    use super::{Effect, effects};
    for (read, empty) in [
        ("print(t.other)", true),
        ("print(t.tag)", false),
        ("print(t[arg[1]])", false),
        ("return t", false),
    ] {
        let bodies = project(&format!("local t={{tag='value'}} {read}"));
        let entry = bodies[0].as_ref().unwrap();
        let folded = effects(entry).any(|effect| matches!(effect, Effect::EmptyRecord(_)));
        assert_eq!(folded, empty, "{read}");
    }
}

#[test]
fn environment_homes_follow_lexical_identity_and_activation() {
    use super::{Effect, effects};
    let source = "
        local function make()
            local value=7
            return function() return value end
        end
        local function other()
            local value=9
            return function() return value end
        end
        local a=make()
        local b=other()
        print(a()+b())";
    for (input, repeated) in [(source.to_owned(), false), (source.replace("b=other()", "b=make()"), true)] {
        let bodies = project(&input);
        let home = |index: usize| {
            effects(bodies[index].as_ref().unwrap()).find_map(|effect| match effect {
                Effect::Environment { slot, .. } => Some(slot),
                _ => None,
            })
        };
        assert_eq!(home(1), home(2));
        assert_eq!(home(1).is_none(), repeated);
        if !repeated {
            assert_eq!(home(3), home(4));
            assert!(home(3).is_some());
            assert_ne!(home(1), home(3));
            assert_ne!(home(0), home(1));
        }
    }
}

#[test]
fn dropping_an_unread_capture_preserves_its_initializer_effect() {
    use super::{Effect, effects};
    for (call, observed) in [("", false), ("read()", true)] {
        let input = format!(
            "local function owner()
                local n=print('observed')
                local function read() return n end
                {call}
            end
            owner()"
        );
        let bodies = project(&input);
        let owner = bodies[1].as_ref().unwrap();
        assert!(effects(owner).any(|row| matches!(row, Effect::Line)));
        assert_eq!(
            effects(owner).any(|row| matches!(row, Effect::Environment { write: true, .. })),
            observed
        );
    }
}

#[test]
fn a_nil_declaration_and_a_later_nil_reset_have_different_reaching_values() {
    use super::{Effect, effects};
    for (assignment, direct) in [
        ("f=function() return 7 end", true),
        ("f=function() return 7 end f=nil", false),
        ("f=function() return 7 end if arg[1] then f=nil end", false),
        ("f=function() return 7 end for i=1,2 do f=nil end", false),
        ("if arg[1] then f=function() return 7 end end", false),
    ] {
        let source = format!(
            "local function make()
                local t={{}}
                setmetatable(t, {{}})
                local f
                {assignment}
                return function() return f() end
            end
            local call=make()
            print(call())"
        );
        let bodies = project(&source);
        let caller = bodies[3].as_ref().unwrap();
        assert_eq!(
            effects(caller).any(|row| matches!(row, Effect::Direct(2))),
            direct,
            "{assignment}"
        );
    }
}

#[test]
fn publication_through_a_cached_table_preserves_only_definite_methods() {
    use super::{Effect, effects};
    let install = "function T:m() return 7 end";
    for (method, direct) in [
        (install.to_owned(), true),
        (format!("if arg[1] then {install} end"), false),
        (format!("{install} T.m=nil"), false),
    ] {
        let source = format!(
            "local loaded
            local function make()
              local T={{tag='type'}}
              function T.new() return setmetatable({{}}, {{__index=T}}) end
              {method}
              return {{class=T}}
            end
            local function get()
              if not loaded then loaded=make() end
              return loaded
            end
            local T=get().class
            local v=T.new()
            return v:m()"
        );
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        assert_eq!(matches!(effects(root).last(), Some(Effect::Direct(3))), direct);
    }
}

#[test]
fn only_definite_own_numbers_shadow_an_index_redirect() {
    use super::{Effect, effects};
    for (initializer, write, folded) in [
        ("17", "", true),
        ("17", "v.first = 22", false),
        ("17", "v[arg[1]] = 22", false),
        ("17", "v.first = nil", false),
        ("arg[1] and 17 or nil", "", false),
        ("nil", "", false),
    ] {
        let input = format!(
            "local parent = {{first = 89}}
             local function new()
                local obj = {{storage = nil, first = {initializer}, last = 1}}
                return setmetatable(obj, {{__index = parent}})
             end
             local v = new()
             {write}
             print(v.first)"
        );
        let bodies = project(&input);
        let entry = bodies[0].as_ref().unwrap();
        let constant = effects(entry).any(|e| matches!(e,
            Effect::Constant(value) if value.as_int() == Some(17)));
        assert_eq!(constant, folded, "{input}");
    }
}

#[test]
fn discard_only_quiet_constructions_with_no_surviving_identity() {
    use super::{Effect, effects};
    let input = include_str!("../../../../quench-bench/primitives/cd/vector_own.lua");
    for (inside, after, discard) in [
        ("", "", true),
        ("print(7)", "", false),
        ("Vector.saved = obj", "", false),
        ("if arg[2] then error('invalid') end", "", false),
        ("", "print(v == Vector)", false),
        ("", "print(v[arg[2]])", false),
        ("", "Vector.saved = v", false),
    ] {
        let src = input
            .replace("return setmetatable", &format!("{inside}\n    return setmetatable"))
            .replace("total + v.first_idx", &format!("total + v.first_idx\n    {after}"));
        let solved = project(&src);
        let root = solved[0].as_ref().unwrap();
        let called = effects(root).any(|e| matches!(e, Effect::Direct(_)));
        assert_eq!(!called, discard, "{src}");
        if discard {
            assert_eq!(solved.iter().flatten().count(), 1);
            assert!(effects(root).any(|e| matches!(e, Effect::Constant(v) if v.as_int() == Some(1))));
        }
    }
}
