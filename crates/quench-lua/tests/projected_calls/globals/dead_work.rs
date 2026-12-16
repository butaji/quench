//! Dead reads, stores and failures: what a body keeps once its unobserved work is removed.
use super::super::project;

const PROTECTED: &str = "local function fail(name)
    error('absent '..name)
end
local function test()
    local ok, detail=pcall(fail, 'module')
    local function read() return detail end
    if ok then print(read()) end
end
test()
";

#[test]
fn only_an_unobserved_quiet_failure_can_reduce_to_its_status() {
    use super::super::{Effect, effects};
    for (source, discard) in [
        (PROTECTED.to_owned(), true),
        (PROTECTED.replace("if ok", "if not ok"), false),
        (PROTECTED.replace("error(", "print('notice') error("), false),
        (PROTECTED.replace("error(", "_G.saved=name error("), false),
    ] {
        let bodies = project(&source);
        let owner = bodies[2].as_ref().unwrap();
        let constant = effects(owner).any(|row| matches!(row,
            Effect::Constant(v) if v == quench_runtime::Value::FALSE));
        assert_eq!(constant, discard, "{source}");
        if discard {
            assert!(owner.exits.abrupt.is_none());
            assert!(bodies[0].as_ref().unwrap().exits.abrupt.is_none());
        }
    }
}

#[test]
fn retiring_one_read_cannot_retire_another_in_the_same_body() {
    use super::super::{Effect, effects};
    for observer in ["", "print(t.tag)", "print(t[arg[1]])"] {
        let input = format!(
            "local function owner()
                local t={{tag='value'}}
                local x=t.tag
                local function read() return x end
                {observer}
            end
            owner()"
        );
        let bodies = project(&input);
        let owner = bodies[1].as_ref().unwrap();
        assert_eq!(
            effects(owner).any(|row| matches!(row, Effect::EmptyRecord(_))),
            observer.is_empty()
        );
    }
}

#[test]
fn a_later_store_is_invisible_only_to_a_single_earlier_read() {
    use super::super::{Effect, effects};
    for (earlier, repeat, absent) in [
        ("", "", true),
        ("t.x=f", "", false),
        ("t[arg[1]]=f", "", false),
        ("", "load('x')", false),
    ] {
        let source = format!(
            "local t={{}}
             local function f() return 1 end
             local function load(k)
                 local v=t[k]
                 if v==nil then v=f t[k]=v end
                 return v
             end
             {earlier}
             load('x')
             {repeat}"
        );
        let bodies = project(&source);
        let loader = bodies.iter().flatten().find(|b| b.source == 2).unwrap();
        let missing = effects(loader).any(|e| matches!(e, Effect::Constant(v) if v.is_undefined()));
        assert_eq!(missing, absent, "{source}");
    }
}

#[test]
fn distinct_dispatch_keys_preserve_their_own_initializer_edges() {
    use super::super::{Effect, effects};
    for (guard, definite) in [("true", true), ("arg[1]", false)] {
        let source = format!(
            "local modules={{}}
             local function load(name) return modules[name]() end
             modules.other=function() return {{}} end
             modules.main=function()
               local T={{tag='type'}}
               if {guard} then function T.new() return 7 end end
               local S={{}}
               local other=load('other')
               function S:run() return T.new() end
               return S
             end
             local s=load('main')
             print(s:run())"
        );
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        let folded = effects(root).any(|e| matches!(e, Effect::Constant(n) if n.as_int() == Some(7)));
        assert_eq!(folded, definite, "{guard}");
    }
}

#[test]
fn numeric_host_leaves_do_not_keep_unreachable_protected_calls_alive() {
    use super::super::{Effect, effects};
    for op in ["floor", "sin", "cos"] {
        let source = format!("{PROTECTED}
            local n=arg[1] and 1.25 or 2.25
            if math.{op}(n)==1 then print(1) else print(2) end");
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        assert!(effects(root).any(|effect| matches!(effect, Effect::Callee(_))), "{op}");
        assert!(bodies[1].is_none(), "{op}");
        assert!(bodies.iter().flatten().all(|body| body.source <= 2), "{op}");
    }
}

#[test]
fn constant_parameter_requires_agreement_across_calls_and_writes() {
    use super::super::{Effect, effects};
    for (mutation, argument, folded) in [
        ("", "7", true),
        ("x=8", "7", false),
        ("", "arg[1] and 7 or 8", false),
        ("", "-0.0", false),
    ] {
        let source = format!("local function make(x)
            local function read() return x end
            {mutation}
            return read
        end
        local f=make({argument})
        print((f()))");
        let bodies = project(&source);
        let read = bodies.iter().flatten().find(|body| body.source == 2).unwrap();
        let fixed = effects(read).any(|e| matches!(e, Effect::Constant(v) if v.as_int() == Some(7)));
        assert_eq!(fixed, folded, "{source}");
    }
}
