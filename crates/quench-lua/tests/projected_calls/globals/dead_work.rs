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

fn receiver_cell(bodies: &[Option<super::super::Solved>], root: usize) -> bool {
    use super::super::{Effect, effects};
    // Both fixtures define each, test and the nested callback in this order.
    let callback = bodies.iter().flatten().find(|b| b.source as usize == root + 3).unwrap();
    let Some(cell) = effects(callback).find_map(|effect| match effect {
        Effect::Environment { slot, write: false, .. } => Some(slot),
        _ => None,
    }) else { return false };
    let entry = bodies[root].as_ref().unwrap();
    assert!(effects(entry).any(|row| matches!(row,
        Effect::Environment { slot, write: true, .. } if slot == cell)));
    true
}

fn reaches_callback(bodies: &[Option<super::super::Solved>], root: usize) -> bool {
    use super::super::Effect;
    bodies[root].as_ref().unwrap().before.iter().flatten().any(|row| {
        let Some(Effect::Direct(id)) = row.effect else { return false };
        let callee = bodies[id as usize].as_ref().unwrap();
        callee.source as usize == root + 3 && row.arguments.is_some_and(|args| args.count() == 1)
    })
}

#[test]
fn captured_receiver_needs_one_identity_across_activations() {
    let input = include_str!("../../../../../quench-bench/primitives/cd/captured.lua");
    let fresh = input.replace("if test(receiver,i)", "local r={} r.limit=i if test(r,i)");
    let assigned = input.replace("return each(", "receiver={} receiver.limit=1 return each(");
    let bodies = project(input);
    assert!(receiver_cell(&bodies, 0));
    assert!(reaches_callback(&bodies, 0));
    let write = input.replace("return each(", "receiver.limit=i return each(");
    let change = input.replace("callback(value)", "callback(value+1)");
    assert!(!reaches_callback(&project(&write), 0));
    assert!(!reaches_callback(&project(&change), 0));
    assert!(!receiver_cell(&project(&fresh), 0));
    assert!(!receiver_cell(&project(&assigned), 0));
}

fn solve_js(input: &str) -> (quench_runtime::ResidualProgram, Vec<Option<super::super::Solved>>) {
    let source = format!("(function (exports, require, module, __filename, __dirname) {{{input}\n}});");
    let program = quench_runtime::Engine::specialize(&source, "receiver.js").unwrap();
    let bodies = solve_js_body(&program, 1);
    (program, bodies)
}

fn solve_js_body(program: &quench_runtime::ResidualProgram, root: u32) -> Vec<Option<super::super::Solved>> {
    use super::super::{Abstract, AbstractFrame, Slot, abstract_program, staged};
    let set = staged::program_set::ProgramSet::new(vec![program]).unwrap();
    let mut stage = Abstract::default();
    stage.close_host(vec!["console".to_owned(), "process".to_owned()]);
    let mut entry = AbstractFrame::new(usize::from(program.function(root as usize).registers), Slot::ANY);
    entry.slots.fill(Slot::ANY);
    abstract_program::solve_set(&mut stage, &set, (root, entry))
}

#[test]
fn captured_receiver_reaches_the_same_rows_from_js() {
    let input = include_str!("../../../../../quench-bench/primitives/cd/captured.js");
    let (program, bodies) = solve_js(input);
    assert!(receiver_cell(&bodies, 1));
    assert!(reaches_callback(&bodies, 1));

    // The comparison overwrites a dead receiver temporary. Its fused return
    // reads the new boolean even though the incoming slot holds an object.
    let callback = bodies[4].as_ref().unwrap();
    let (ins, row) = program.function(4).instructions().zip(&callback.before)
        .find_map(|(ins, row)| {
            let row = row.as_ref()?;
            row.returned.as_ref().map(|_| (ins, row))
        }).unwrap();
    let result = ins.result_register();
    assert_ne!(row.slots[result.index()].ty, callback.returned.ty);
    assert_eq!(row.read_slot(result), Some(callback.returned));
}

#[test]
fn captured_receiver_borrows_the_callers_cell_across_applied_calls() {
    use super::super::{Effect, effects};
    let input = include_str!("../../../../../quench-bench/primitives/cd/nested.lua");
    let bodies = project(input);
    let cell = |source| {
        let body = bodies.iter().flatten().find(|b| b.source == source).unwrap();
        effects(body).find_map(|effect| match effect {
            Effect::Environment { slot, write: false, .. } => Some(slot),
            _ => None,
        })
    };
    let shared = cell(6).expect("outer callback reads the receiver");
    assert_eq!(cell(4), Some(shared), "inner callback must read the same cell");
    let caller = bodies[8].as_ref().unwrap();
    assert!(effects(caller).any(|row| matches!(row,
        Effect::Environment { slot, write: true, .. } if slot == shared)));
}

#[test]
fn packed_arguments_preserve_the_consumers_abrupt_exit() {
    use super::super::{Effect, effects};
    for (statement, throws) in [("return a+b", false), ("error(b)", true)] {
        let bodies = project(&format!(
            "local function last() return 7 end
             local function consume(a,b) {statement} end
             local function invoke() return consume(2,last()) end
             invoke()"));
        let wrapper = bodies[3].as_ref().unwrap();
        assert!(effects(wrapper).any(|e| matches!(e, Effect::Pack(Some(_)))));
        assert_eq!(wrapper.exits.abrupt.is_some(), throws, "{statement}");
    }
}

#[test]
fn counted_call_sums_require_a_bounded_integer_result() {
    use super::super::{Effect, effects};
    let input = include_str!("../../../../../quench-bench/primitives/cd/nested.lua");
    let integer_output = |source: &str| {
        let bodies = project(source);
        effects(bodies[0].as_ref().unwrap()).any(|row| matches!(row, Effect::Line))
    };
    assert!(integer_output(input));
    let overflow = input.replace("local total=0\nfor n", "local total=2147483646\nfor n");
    let fractional = input.replace("return a+b", "return a+b+0.5");
    assert_ne!(overflow, input);
    assert_ne!(fractional, input);
    assert!(!integer_output(&overflow));
    assert!(!integer_output(&fractional));
}

/// visit reads storage, last, storage again, then the capacity of that storage.
fn capacity_base(bodies: &[Option<super::super::Solved>], source: u32, read: usize) -> super::Type {
    use super::super::{Effect, effects};
    use quench_runtime::staged::abstract_frame::Access;
    let visit = bodies.iter().flatten().find(|b| b.source == source).unwrap();
    effects(visit).filter_map(|row| match row {
        Effect::Field { base, access: Access::Read(..), .. } => Some(base.ty),
        _ => None,
    }).nth(read).expect("capacity read")
}

#[test]
fn optional_field_is_present_on_the_checked_edge_in_both_languages() {
    use super::super::{Type, ValueType};
    let lua = include_str!("../../../../../quench-bench/primitives/cd/optional.lua");
    let js = include_str!("../../../../../quench-bench/primitives/cd/optional.js");
    let object = Type::language(ValueType::Object);
    assert_eq!(capacity_base(&project(lua), 3, 3), object);
    assert_eq!(capacity_base(&solve_js(js).1, 4, 3), object);
}

#[test]
fn capacity_stays_present_across_numeric_comparison_and_capture() {
    use super::super::{NIL, Type, ValueType, Lattice};
    let lua = include_str!("../../../../../quench-bench/primitives/cd/optional.lua");
    let js = include_str!("../../../../../quench-bench/primitives/cd/optional.js");
    let object = Type::language(ValueType::Object);
    // The second capacity read supplies the argument to the captured allocator.
    assert_eq!(capacity_base(&project(lua), 3, 5), object);
    // A JS read must also have a definite own property at every site.
    let own = js.replace("const t={};\n    t.n=n;", "const t={n:n};");
    assert_ne!(own, js);
    assert_eq!(capacity_base(&solve_js(&own).1, 4, 5), object);
    let changed = lua.replace("v.storage=array(v.storage.n", "v.storage=nil v.storage=array(v.storage.n");
    assert_eq!(capacity_base(&project(&changed), 3, 5), object.join(NIL));
}

#[test]
fn repeated_capacity_uses_the_tested_integer_interval() {
    use super::super::{Effect, Solved};
    use quench_runtime::staged::abstract_frame::Access;

    fn capacity(bodies: &[Option<Solved>], source: u32) -> super::super::Type {
        let visit = bodies.iter().flatten().find(|b| b.source == source).unwrap();
        visit.before.windows(2).filter_map(|pair| {
            let Effect::Field { access: Access::Read(dst, _), .. } = pair[0].as_ref()?.effect? else {
                return None;
            };
            Some(pair[1].as_ref()?.slots[dst.index()].ty)
        }).filter(|ty| ty.is_subtype(super::super::Type::NUMBER)).nth(1).expect("second capacity read")
    }

    let lua = include_str!("../../../../../quench-bench/primitives/cd/optional.lua")
        .replace("v.last>v.storage.n", "12>v.storage.n");
    let js = include_str!("../../../../../quench-bench/primitives/cd/optional.js")
        .replace("const t={};\n    t.n=n;", "const t={n:n};")
        .replace("v.last>v.storage.n", "12>v.storage.n");
    for ty in [capacity(&project(&lua), 3), capacity(&solve_js(&js).1, 4)] {
        let range = ty.int_range().expect("the same guarded integer");
        assert!((0..=6).contains(&range.min) && (10..12).contains(&range.max), "{range:?}");
    }
    let changed = lua.replace("v.storage=array(v.storage.n", "v.storage.n=19 v.storage=array(v.storage.n");
    let value = capacity(&project(&changed), 3);
    assert!(value.int_range().is_none_or(|range| range.max >= 19), "{value:?}");
}

#[test]
fn optional_field_expires_on_an_alias_write() {
    use super::super::{NIL, Type, ValueType, Lattice};
    let lua = include_str!("../../../../../quench-bench/primitives/cd/optional.lua");
    let changed = lua.replace("if v.storage==nil", "local alias=v if v.storage==nil")
        .replace("elseif v.last>", "else alias.storage=nil if v.last>")
        .replace("v.last=v.last+1", "end v.last=v.last+1");
    assert_eq!(capacity_base(&project(&changed), 3, 3), Type::language(ValueType::Object).join(NIL));
}

#[test]
fn shared_capacity_reads_join_numeric_storage_only_for_their_own_sites() {
    use super::super::{LuaHost, compiler, staged};
    use staged::{closed_world, program_set::ProgramSet, proofs::ClosedRep};
    let input = include_str!("../../../../../quench-bench/primitives/cd/choice.lua");
    let fields = |src: &str| {
        let program = compiler::compile_chunk(src.as_bytes(), "capacity.lua").unwrap();
        let set = ProgramSet::new(vec![&program]).unwrap();
        let stage = closed_world::Stage::bare_host(&LuaHost::new("capacity.lua", Vec::new()), "_G");
        let world = closed_world::solve(stage, &set, &[0]).unwrap();
        world.storage().sites().iter().flat_map(|s| s.fields())
            .filter_map(|(_, rep)| *rep).collect::<Vec<_>>()
    };
    use ClosedRep::{Float64, Int32};
    assert_eq!(fields(input), [Float64, Float64]);
    assert_eq!(fields(&input.replace("10.5", "10")), [Int32, Int32]);
    let distinct = input.replace("print(capacity(v))", "print(capacity(v)+a.n)");
    let mixed = fields(&distinct);
    assert!(mixed.contains(&Int32) && mixed.contains(&Float64), "{mixed:?}");
}

#[test]
fn xor_prefix_requires_an_isolated_unit_reduction() {
    use super::super::{Effect, Solved, effects};
    let lua = include_str!("../../../../../quench-bench/primitives/cd/xor.lua");
    let js = include_str!("../../../../../quench-bench/primitives/cd/xor.js");
    let aligned = |body: &Solved| effects(body).any(|row| matches!(row, Effect::Align(_)));
    let lua_proof = |source: &str| aligned(project(source)[0].as_ref().unwrap());
    let js_proof = |source: &str| aligned(solve_js(source).1[1].as_ref().unwrap());
    assert!(lua_proof(lua));
    assert!(js_proof(js));
    assert!(lua_proof(&lua.replace("total = 0", "total = -17")));
    for (from, to) in [
        ("1, n", "2, n"),
        ("1, n", "1, n, 2"),
        ("total ~ i", "total + i"),
        ("total ~ i", "total ~ (i+1)"),
        ("2000000", "12.5"),
        ("2000000", "-1"),
    ] {
        assert!(!lua_proof(&lua.replace(from, to)), "{to}");
    }
    for (from, to) in [
        ("i = 1", "i = 2"),
        ("i <= n", "i < n"),
        ("++i", "i+=2"),
        ("total ^= i", "total += i"),
        ("total ^= i", "{ total ^= i; console.log(i); }"),
        ("2000000", "2147483647"),
    ] {
        assert!(!js_proof(&js.replace(from, to)), "{to}");
    }
}

#[test]
fn guarded_xor_requires_an_invariant_threshold_and_private_limit() {
    use super::super::{Effect, Solved, effects};
    let lua = include_str!("../../../../../quench-bench/primitives/cd/guard.lua");
    let js = include_str!("../../../../../quench-bench/primitives/cd/guard.js");
    let bindings = |body: &Solved| effects(body).filter(|row| matches!(row, Effect::Align(_))).count();
    let lua_count = |source: &str| bindings(project(source)[0].as_ref().unwrap());
    let js_count = |source: &str| bindings(solve_js(source).1[1].as_ref().unwrap());
    assert_eq!(lua_count(lua), 2);
    assert_eq!(js_count(js), 2);
    for (from, to) in [
        ("i < limit", "i >= limit"),
        ("i < limit", "i < total"),
        ("i < limit", "i + 1 < limit"),
        ("999998", "-1"),
        ("999998", "2.5"),
        ("999998", "2147483648"),
    ] {
        assert_eq!(lua_count(&lua.replace(from, to)), 0, "{to}");
        assert_eq!(js_count(&js.replace(from, to)), 0, "{to}");
    }
    assert_eq!(lua_count(&lua.replace("total=total ~ i", "print(i) total=total ~ i")), 0);
    assert_eq!(js_count(&js.replace("total ^= i;", "{ console.log(i); total ^= i; }")), 0);
    assert_eq!(js_count(&js.replace("console.log(total)", "console.log(total + n)")), 0);
}

#[test]
fn field_xor_keeps_the_read_and_requires_a_pure_guard() {
    use super::super::{Effect, Solved, effects};
    let lua = include_str!("../../../../../quench-bench/primitives/cd/field.lua");
    let js = include_str!("../../../../../quench-bench/primitives/cd/field.js");
    let bindings = |body: &Solved| effects(body).filter(|row| matches!(row, Effect::Align(_))).count();
    let has_read = |body: &Solved| {
        use quench_runtime::staged::abstract_frame::Access;
        effects(body).skip_while(|row| !matches!(row, Effect::Align(_)))
            .nth(2).is_some_and(|row| matches!(row, Effect::Field { access: Access::Read(..), .. }))
    };
    assert!(has_read(project(lua)[0].as_ref().unwrap()));
    assert!(has_read(solve_js(js).1[1].as_ref().unwrap()));
    let lua_count = |source: &str| bindings(project(source)[0].as_ref().unwrap());
    let js_count = |source: &str| bindings(solve_js(source).1[1].as_ref().unwrap());
    assert_eq!(lua_count(lua), 2);
    assert_eq!(js_count(js), 2);
    for (from, to) in [
        ("i < receiver.limit", "i <= receiver.limit"),
        ("999998", "-3"),
        ("999998", "2.5"),
        ("999998", "2147483648"),
    ] {
        assert_eq!(lua_count(&lua.replace(from, to)), 0, "{to}");
        assert_eq!(js_count(&js.replace(from, to)), 0, "{to}");
    }
    let lua = lua.replace("for i", "local alias = receiver\nfor i");
    let js = js.replace("for (", "const alias = receiver;\nfor (");
    assert_eq!(lua_count(&lua.replace("if i", "alias.limit = i\n    if i")), 0);
    assert_eq!(js_count(&js.replace("if (i", "alias.limit = i;\n    if (i")), 0);
}

#[test]
fn direct_xor_keeps_the_predicate_call_and_rejects_changed_comparisons() {
    use super::super::{Effect, Solved, effects};
    let lua = include_str!("../../../../../quench-bench/primitives/cd/direct.lua");
    let js = include_str!("../../../../../quench-bench/primitives/cd/direct.js");
    let check = |body: &Solved, n| {
        assert_eq!(effects(body).filter(|row| matches!(row, Effect::Align(_))).count(), n);
        assert!(effects(body).any(|row| matches!(row, Effect::Direct(_))));
    };
    check(project(lua)[0].as_ref().unwrap(), 2);
    check(solve_js(js).1[1].as_ref().unwrap(), 2);
    let module = quench_runtime::Engine::specialize_module(js, "receiver.mjs").unwrap();
    check(solve_js_body(&module, 0)[0].as_ref().unwrap(), 2);
    for changed in [
        lua.replace("i<receiver.limit", "i<=receiver.limit"),
        lua.replace("i<receiver.limit", "receiver.limit<i"),
        lua.replace("if test(receiver,i)", "if test(receiver,i+1)"),
        lua.replace("return i", "print(i) return i"),
    ] {
        check(project(&changed)[0].as_ref().unwrap(), 0);
    }
    for changed in [
        js.replace("i < receiver.limit", "i <= receiver.limit"),
        js.replace("i < receiver.limit", "receiver.limit < i"),
        js.replace("if (test(receiver, i)", "if (test(receiver, i + 1)"),
        js.replace("return i", "console.log(i); return i"),
    ] {
        check(solve_js(&changed).1[1].as_ref().unwrap(), 0);
    }
}

#[test]
fn shifted_xor_requires_exact_inputs_and_a_private_bound() {
    use super::super::{Effect, Solved, effects};
    let lua = include_str!("../../../../../quench-bench/primitives/cd/constant.lua");
    let js = include_str!("../../../../../quench-bench/primitives/cd/constant.js");
    let aligned = |body: &Solved| effects(body).filter(|row| matches!(row, Effect::Align(_))).count();
    let count_lua = |source: &str| aligned(project(source)[0].as_ref().unwrap());
    let count_js = |source: &str| {
        let module = quench_runtime::Engine::specialize_module(source, "offset.mjs").unwrap();
        aligned(solve_js_body(&module, 0)[0].as_ref().unwrap())
    };
    assert_eq!(count_lua(lua), 2);
    assert_eq!(count_js(js), 2);
    assert_eq!(aligned(solve_js(js).1[1].as_ref().unwrap()), 2);
    for (from, to) in [
        ("i + offset", "i - offset"),
        ("i + offset", "i + i"),
        ("value < limit", "value <= limit"),
        (" 5 ", " 1.5 "),
        (" 5 ", " 2147483647 "),
    ] {
        assert_eq!(count_lua(&lua.replace(from, to)), 0, "{to}");
        assert_eq!(count_js(&js.replace(from, to)), 0, "{to}");
    }
    // Reading the original input is safe. Reusing its temporary first
    // forces the condition to observe the private copy instead.
    assert_eq!(count_js(&js.replace("process.argv[3]", "n")), 2);
    let observed = js.replace("const offset = process.argv[3]", "const other = process.argv[3]; const offset = n");
    assert_eq!(count_js(&observed), 0);
    assert_eq!(count_js(&js.replace("console.log(total)", "console.log(total + n)")), 0);
}

#[test]
fn captured_xor_needs_a_pure_callback_and_unchanged_index() {
    use super::super::{Effect, Solved, effects};
    let lua = include_str!("../../../../../quench-bench/primitives/cd/captured.lua");
    let js = include_str!("../../../../../quench-bench/primitives/cd/captured.js");
    let count = |body: &Solved| effects(body).filter(|row| matches!(row, Effect::Align(_))).count();
    let module = quench_runtime::Engine::specialize_module(js, "callback.mjs").unwrap();
    assert_eq!(count(solve_js_body(&module, 0)[0].as_ref().unwrap()), 2);
    assert_eq!(count(solve_js(js).1[1].as_ref().unwrap()), 2);
    assert_eq!(count(project(lua)[0].as_ref().unwrap()), 2);
    for (from, to) in [("callback(value)", "callback(value+1)"), ("return value", "print(value) return value"),
                       ("return each(", "receiver.limit=i return each(")] {
        assert_eq!(count(project(&lua.replace(from, to))[0].as_ref().unwrap()), 0, "{to}");
    }
    let write = js.replace("return each(", "receiver.limit=i; return each(");
    assert_eq!(count(solve_js(&write).1[1].as_ref().unwrap()), 0);
}

#[test]
fn protected_literal_keeps_the_payload_and_observable_steps() {
    use super::super::{Effect, effects};
    let quiet = "local function probe() error('missing') end
        local ok, message = pcall(probe, 'input')
        print(ok, message)";
    for (source, fold) in [
        (quiet.to_owned(), true),
        (quiet.replace("error(", "print('notice') error("), false),
        (quiet.replace("error(", "_G.saved=1 error("), false),
    ] {
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        let status = effects(root).any(|e| matches!(e, Effect::Constant(v) if v == quench_runtime::Value::FALSE));
        assert_eq!(status, fold, "{source}");
        if fold {
            assert!(effects(root).any(|e| matches!(e, Effect::Literal(_))));
            assert!(!effects(root).any(|e| matches!(e, Effect::Direct(_))));
        }
    }
}

#[test]
fn fused_alias_reads_the_record_after_reusing_a_numeric_temporary() {
    use super::super::{Effect, compiler};
    let input = include_str!("../../../../../quench-bench/primitives/cd/vector_return.lua");
    for source in [input.to_owned(), input.replace("first_idx = 1,", "first_idx = 1.25,")] {
        let program = compiler::compile_chunk(source.as_bytes(), "returns.lua").unwrap();
        let bodies = project(&source);
        let body = bodies[1].as_ref().unwrap();
        let (dst, src, row) = program.function(1).instructions().zip(&body.before)
            .find_map(|(ins, row)| {
                let row = row.as_ref()?;
                let Effect::Alias(src) = row.effect? else { return None };
                ins.returns_from_frame().then_some((ins.result_register(), src, row))
            }).unwrap();
        assert_ne!(dst, src);
        assert_ne!(row.slots[dst.index()].ty, body.returned.ty);
        assert_eq!(row.read_slot(src), Some(row.slots[src.index()]));
        assert_eq!(row.read_slot(dst), Some(body.returned));

        // A later specialization can introduce a read of the old slot.
        let mut overlapping = row.clone();
        overlapping.effect = Some(Effect::Alias(dst));
        assert_eq!(overlapping.read_slot(dst), Some(row.slots[dst.index()]));
    }
}

#[test]
fn canonical_products_retain_signed_zero_and_overflow() {
    for (expr, expected) in [
        ("x * 2", Some((0, 14))),
        ("2 * x", Some((0, 14))),
        ("x * -2", None),
        ("-2 * x", None),
        ("x * 1073741824", None),
    ] {
        let input = format!(
            "function product(x) {{ return {expr}; }}
             console.log(product(process.argv[2] ? 7 : 0));"
        );
        let (_, bodies) = solve_js(&input);
        let product = bodies.iter().flatten().find(|b| b.source == 2).unwrap();
        let range = product.returned.ty.int_range().map(|r| (r.min, r.max));
        assert_eq!(range, expected, "{expr}");
    }
}
