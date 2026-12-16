//! A changing field may be an arithmetic input, never evidence that the
//! next iteration takes the same control path.
use super::{Effect, project};
use quench_runtime::Value;
use quench_runtime::dense_map::FlatSet;

fn result(update: &str, dt: &str, count: &str, expected: &str) -> Option<Value> {
    let source = format!(
        "local S={{}}
         local Point={{_CLASS='Point'}}
         function Point.new()
             local obj={{x=0.0,y=0.0}}
             return setmetatable(obj,{{__index=Point}})
         end
         function Point:advance(dt)
             {update}
             self.y=self.y+self.x
         end
         function S:run(n)
             local p=Point.new()
             for i=1,n do p:advance({dt}) end
             return p.y=={expected}
         end
         if S:run({count}) then print('yes') else print('no') end"
    );
    let bodies = project(&source);
    bodies[0]
        .as_ref()?
        .before
        .iter()
        .flatten()
        .find_map(|row| match row.effect {
            Some(Effect::Constant(v)) if v == Value::TRUE || v == Value::FALSE => Some(v),
            _ => None,
        })
}

#[test]
fn the_counter_cannot_become_a_loop_invariant_argument() {
    let update = "self.x=self.x+dt";
    assert_eq!(
        result(update, "i", "1000", "167167000.0"),
        Some(Value::TRUE)
    );
    assert_eq!(
        result(update, "0.25", "1000", "125125.0"),
        Some(Value::TRUE)
    );
    let twice = "self.x=self.x+dt self.y=self.y+self.x";
    assert_eq!(
        result(twice, "0.25", "1000", "125125.0"),
        Some(Value::FALSE)
    );
}

#[test]
fn a_conditional_write_or_unknown_count_does_not_license_replay() {
    let branch = "if self.x<0.5 then self.x=self.x+dt end";
    assert_eq!(result(branch, "0.25", "1000", "125125.0"), None);
    assert_eq!(
        result("self.x=self.x+dt", "0.25", "tonumber(arg[1])", "125125.0"),
        None
    );
}

#[test]
fn closed_motion_and_its_negated_check_have_opposite_answers() {
    let source = include_str!("../../../../quench-bench/lua/awfy/nbody.lua");
    let inverted = source.replace("return result ==", "return result ~=");
    assert_ne!(source, inverted);
    for (chunk, expected) in [(source, Value::TRUE), (inverted.as_str(), Value::FALSE)] {
        let bodies = project(chunk);
        let root = bodies[0].as_ref().unwrap();
        let answers: Vec<_> = super::effects(root)
            .filter_map(|effect| match effect {
                Effect::Constant(v) if v == Value::TRUE || v == Value::FALSE => Some(v),
                _ => None,
            })
            .collect();
        assert_eq!(answers, [expected]);
    }
}

#[test]
fn closed_motion_provisions_every_dispatch_version_and_preserves_calls() {
    use quench_runtime::staged::{closed_world, program_set::ProgramSet};

    let source = include_bytes!("../../../../quench-bench/lua/awfy/nbody.lua");
    let program = super::compiler::compile_chunk(source, "motion.lua").unwrap();
    let set = ProgramSet::new(vec![&program]).unwrap();
    let stage = closed_world::Stage::bare_host(&super::LuaHost::new("motion.lua", Vec::new()), "_G");
    let world = closed_world::solve(stage, &set, &[0]).unwrap();
    let mut versions = FlatSet::new();
    let mut held_fields = FlatSet::new();
    let mut transfers = 0;
    for index in 0..world.summary_count() as u32 {
        transfers += check_motion_function(&world, &set, index, &mut versions, &mut held_fields);
    }
    assert!(transfers > 0);
    assert!(versions.len() >= 2);
    assert!(versions.iter().all(|version| held_fields.contains(version)));
}

/// Checks each row of the proven function `index` of the closed motion world: its direct targets are
/// reached, its static results are held, and its closure allocations and name loads transfer.
/// Returns the number of transfers and records the dispatch versions and the held field functions.
fn check_motion_function(
    world: &quench_runtime::staged::closed_world::ClosedWorld,
    set: &quench_runtime::staged::program_set::ProgramSet<'_>,
    index: u32,
    versions: &mut FlatSet<u32>,
    held_fields: &mut FlatSet<u32>,
) -> u32 {
    let Some(source) = world.proven(|p| p.source_of(index)) else { return 0 };
    let mut transfers = 0;
    for (pc, instruction) in set.instructions(source).into_iter().enumerate() {
        let Some(row) = world.row(index, pc) else { continue };
        let held = world.proven(|p| p.static_result(set, index, pc, instruction)).unwrap();
        if held.is_some() && matches!(row.effect(), Some(Effect::Field { .. })) {
            held_fields.insert(index);
        }
        if let Some(Effect::Direct(target)) = row.effect() {
            assert!(world.reached(target));
            assert!(held.is_none());
            if target as usize >= set.function_count() {
                versions.insert(target);
            }
        }
        if transfers_at(world, set, index, source, pc, instruction) {
            transfers += 1;
        }
    }
    transfers
}

/// Whether the row at `pc` of function `index` (`source`) is a closure allocation or a name load that
/// transfers its held value, which the transfer leaves a no-op.
fn transfers_at(
    world: &quench_runtime::staged::closed_world::ClosedWorld,
    set: &quench_runtime::staged::program_set::ProgramSet<'_>,
    index: u32,
    source: u32,
    pc: usize,
    instruction: quench_runtime::bytecode::WideInstruction,
) -> bool {
    use quench_runtime::staged::Operation;

    let held = world.proven(|p| p.static_result(set, index, pc, instruction)).unwrap();
    let op = Operation::<(), ()>::decode_projected(instruction, set.context(source), (|| (), ()), false);
    let Some(op @ (Operation::LoadName { .. } | Operation::Allocate {
        allocation: quench_runtime::staged::Allocation::Closure { .. }, ..
    })) = op else {
        return false;
    };
    assert!(matches!(op.transferred(held.as_ref()), Operation::Nop));
    true
}

fn record_initializer(source: &str) -> (Vec<Value>, bool) {
    let bodies = project(source);
    let constants = super::effects(bodies[0].as_ref().unwrap())
        .filter_map(|effect| match effect {
            Effect::Constant(value) => Some(value),
            _ => None,
        })
        .collect();
    let empty = match &bodies[1] {
        Some(builder) => super::effects(builder).any(|effect| matches!(effect, Effect::EmptyRecord(_))),
        None => {
            // A removed builder must also have a virtual call at its original site.
            let program = quench_lua::compiler::compile_chunk(source.as_bytes(), "returns.lua").unwrap();
            let pc = program.function(0).instructions().position(|i| i.op() == quench_runtime::bytecode::Op::Call).unwrap();
            assert!(matches!(bodies[0].as_ref().unwrap().before[pc].as_ref().unwrap().effect, Some(Effect::Virtual)));
            true
        }
    };
    (constants, empty)
}

#[test]
fn private_record_initializer_flows_through_named_and_indexed_reads() {
    for read in ["v.n", "v['n']", "v[key]"] {
        let source = format!(
            "local function make(n) return {{n=n}} end
             local v=make(4) local key='n' print({read})"
        );
        assert_eq!(record_initializer(&source), (vec![Value::number(4.0)], true), "{read}");
    }
}

#[test]
fn private_record_initializer_cannot_hide_a_write_or_an_unknown_observer() {
    for change in ["v.n=9", "v[arg[1]]=9", "local a=v a.n=9"] {
        let source = format!(
            "local function make(n) return {{n=n}} end
             local v=make(4) {change} print(v.n)"
        );
        let (values, _) = record_initializer(&source);
        assert!(!values.contains(&Value::number(4.0)), "{change}");
    }
    let (_, empty) = record_initializer(
        "local function make(n) return {n=n} end
         local v=make(4) print(v.n) print(v[arg[1]])",
    );
    assert!(!empty);
}

#[test]
fn equality_preserves_private_methods_only_for_hook_free_operands() {
    for (other, direct) in [
        ("Node.new(2)", true),
        ("{}", true),
        ("arg[1]", true),
        ("setmetatable({}, {__eq=function(x,y) x.key=3 return false end})", false),
    ] {
        let source = format!(
            "local Node={{}}
             function Node.new(v)
                 return setmetatable({{key=v,parent=nil}},{{__index=Node}})
             end
             function Node:get() return self.key end
             local a=Node.new(1)
             local b={other}
             if a~=b then print(a:get()) end"
        );
        let bodies = project(&source);
        let retained = super::effects(bodies[0].as_ref().unwrap())
            .any(|effect| matches!(effect, Effect::Direct(2)));
        assert_eq!(retained, direct, "{other}");
    }
}

#[test]
fn a_throwing_boolean_access_keeps_the_guard_and_the_normal_method() {
    use super::{Lattice, Type, ValueType};
    let mixed = Type::language(ValueType::Boolean).join(Type::language(ValueType::Object));
    for (other, direct) in [("true", true), ("1", false), ("'value'", false)] {
        let prefix = format!(
            "local Node={{}}
             function Node.new(v) return setmetatable({{key=v}},{{__index=Node}}) end
             function Node:get() return self.key end
             local n=Node.new(1)
             local candidate=arg[1] and {other} or n"
        );
        for action in ["print(candidate:get())", "candidate.item=n print(n:get())"] {
            let bodies = project(&format!("{prefix} {action}"));
            let root = bodies[0].as_ref().unwrap();
            assert_eq!(
                super::effects(root).any(|effect| matches!(effect, Effect::Direct(2))),
                direct,
                "{other} {action}"
            );
            if direct {
                assert!(super::effects(root).any(|effect| {
                    matches!(effect, Effect::Field { base, .. } if base.ty == mixed)
                }));
            }
        }
    }
}

#[test]
fn a_nil_index_may_raise_but_cannot_overwrite_a_method() {
    for (alternative, direct) in [("nil", true), ("'get'", false)] {
        let source = format!(
            "local t={{get=function() return 1 end}}
             local k=arg[1] and 1 or {alternative}
             t[k]=function() return 2 end
             print(t.get())"
        );
        let bodies = project(&source);
        let root = bodies[0].as_ref().unwrap();
        assert!(super::effects(root).any(|effect| matches!(
            effect,
            Effect::Element { bounded: false, write: Some(_), .. }
        )));
        assert_eq!(
            super::effects(root).any(|effect| matches!(effect, Effect::Direct(1))),
            direct,
            "{alternative}"
        );
    }
}

#[test]
fn each_closure_target_inherits_initialization_but_observes_later_resets() {
    for (reset, direct) in [("", true), ("if arg[1] then compare=nil end", false)] {
        let source = format!(
            "local function make()
                 local function compare(a,b) return a-b end
                 local function run(a,b) return compare(a,b) end
                 {reset}
                 return run
             end
             local function other(a,b) return a+b end
             local function apply(fn) return fn(2,1) end
             local first=make()
             print(apply(first))
             print(apply(other))"
        );
        let bodies = project(&source);
        let run = bodies[3].as_ref().unwrap();
        assert_eq!(
            super::effects(run).any(|effect| matches!(effect, Effect::Direct(2))),
            direct,
            "{reset}"
        );
    }
}

#[test]
fn boolean_markers_and_object_payloads_stay_distinct_across_forwarding() {
    use super::{Type, ValueType};
    let bodies = project(
        "local function put(t,v) t.value=v end
         local function insert(t,v) put(t,v) end
         local t={}
         insert(t,true)
         insert(t,false)
         insert(t,{x=1})",
    );
    for source in [1, 2] {
        let payloads: Vec<_> = bodies.iter().flatten()
            .filter(|body| body.source == source)
            .map(|body| body.entries[0].as_ref().unwrap().slots[1].ty)
            .collect();
        assert_eq!(payloads.len(), 2);
        for kind in [ValueType::Boolean, ValueType::Object] {
            assert!(payloads.contains(&Type::language(kind)));
        }
    }
}

#[test]
fn constructor_versions_keep_independent_initializer_readers() {
    for order in [
        "local a=make(true) local b=make(7)",
        "local b=make(7) local a=make(true)",
    ] {
        let bodies = project(&format!(
            "local function make(v) return {{value=v}} end
             {order}
             if a.value then print(b.value) end"
        ));
        let root = bodies[0].as_ref().unwrap();
        assert!(super::effects(root).any(|row| {
            matches!(row, Effect::Constant(n) if n == Value::number(7.0))
        }));
        let constructors = bodies.iter().flatten().filter(|body| body.source == 1);
        for body in constructors {
            let param = body.entries[0].as_ref().unwrap().slots[0];
            let discarded = super::effects(body).any(|row| matches!(row, Effect::EmptyRecord(_)));
            assert_eq!(discarded, param.ty.is_int32(), "{order}");
        }
    }
}

#[test]
fn distinct_factory_calls_keep_their_record_sites_through_updates() {
    let bodies = project(
        "local function new() return {root=nil} end
         local function node(value) return {value=value} end
         local function link(t,x) t.root=x end
         local function put(t,v)
             local x=t.root
             if x then x.value=v else link(t,node(v)) end
         end
         local marks=new()
         local points=new()
         put(marks,true)
         put(points,{x=1})",
    );
    let linked: Vec<_> = bodies.iter().flatten()
        .filter(|body| body.source == 3)
        .map(|body| body.entries[0].as_ref().unwrap().slots[1].value.points)
        .collect();
    assert_eq!(linked.len(), 2);
    assert_ne!(linked[0], linked[1]);
    for source in [1, 2] {
        let records: Vec<_> = bodies.iter().flatten()
            .filter(|body| body.source == source)
            .map(|body| body.returned.value.points)
            .collect();
        assert_eq!(records.len(), 2);
        assert_ne!(records[0], records[1]);
    }
}

#[test]
fn only_a_single_read_can_exclude_a_later_capture_store() {
    let loader = "local value
        local function load()
            local prior = value
            value = 7
            return prior
        end";
    for (calls, absent) in [
        ("return load()", true),
        ("value = 7 return load()", false),
        ("load() return load()", false),
        ("local r for i=1,2 do r=load() end return r", false),
        ("local function seed() value=7 end seed() return load()", false),
    ] {
        let bodies = project(&format!("{loader} {calls}"));
        let result = bodies[0].as_ref().unwrap().returned.ty;
        assert_eq!(result == super::NIL, absent, "{calls} returned {result:?}");
    }
}

#[test]
fn storage_factories_keep_the_owning_callers_apart() {
    let bodies = project(
        "local function alloc(n) local t={} t.n=n return t end
         local function init(owner) owner.data=alloc(10) end
         local a,b={},{}
         init(a) init(b)
         a.data[1]=true
         b.data[1]={x=1}
         return a.data[1]",
    );
    let records: Vec<_> = bodies.iter().flatten()
        .filter(|body| body.source == 1)
        .map(|body| body.returned.value.points)
        .collect();
    assert_eq!(records.len(), 2);
    assert_ne!(records[0], records[1]);
}

#[test]
fn local_record_reads_one_field_from_the_original_register() {
    let bodies = project(
        "local function make(x) local t={value=x} return t end
         local v=make(1) return v.value",
    );
    let body = bodies[1].as_ref().unwrap();
    let writes = super::effects(body).filter(|effect| matches!(effect, Effect::Field { .. })).count();
    assert_eq!(writes, 1);
    assert!(super::effects(body).any(|effect| matches!(effect, Effect::EmptyRecord(_))));
}

#[test]
fn private_integer_records_require_only_payload_observers() {
    for (observer, scalar) in [
        ("print(a:read())", true),
        ("local b=a print(b:read())", true),
        ("a.x=2 print(a:read())", false),
        ("print(a==make(4))", false),
        ("print(a[arg[1]])", false),
        ("local t={a} print(t[1].x)", false),
        ("local function f() return a end print(f())", false),
        ("print(a)", false),
        ("print(getmetatable(a))", false),
        ("return a", false),
    ] {
        let bodies = project(&format!(
            "local T={{}}
             local function make(x)
               local t={{x=x}}
               return setmetatable(t,{{__index=T}})
             end
             function T:read() return self.x end
             local a=make(4) {observer}"
        ));
        let make = bodies[1].as_ref().unwrap();
        assert_eq!(make.returned.ty.is_int32(), scalar, "{observer}");
        if scalar {
            assert!(!super::effects(make).any(|effect| matches!(effect, Effect::EmptyRecord(_))));
        }
    }
}

#[test]
fn the_default_factory_summary_owns_its_table_but_not_its_lexical_environment() {
    // The first named store selects record storage. Both layouts must
    // track the same subsequent indexed definitions per invocation.
    for initialize in ["t.n=n", ""] {
        for order in ["init(a) init(b)", "init(b) init(a)"] {
            let bodies = project(&format!(
                "local function alloc(n) local t={{}} {initialize} return t end
                 local function init(holder) holder.data=alloc(10) end
                 local a,b={{}},{{}}
                 {order}
                 a.data[1]=false
                 b.data[1]={{x=1}}
                 return a.data[1]"
            ));
            let root = bodies[0].as_ref().unwrap();
            assert_eq!(root.returned.ty, super::Type::language(super::ValueType::Boolean), "{initialize} {order}");
        }
    }
}

#[test]
fn register_records_initialize_fields_from_the_original_registers() {
    use quench_runtime::staged::abstract_frame::Access;
    for (fields, expected) in [("x=x,y=y", vec![0, 1]), ("x=z,y=x,z=y", vec![2, 0, 1])] {
        let bodies = project(&format!(
            "local function make(x,y,z) local v={{{fields}}} return v end
             local t=make(1,2,3) return t.x"
        ));
        let sources: Vec<_> = super::effects(bodies[1].as_ref().unwrap())
            .filter_map(|effect| match effect {
                Effect::Field { access: Access::Store(reg), .. } => Some(reg.index()),
                _ => None,
            })
            .collect();
        assert_eq!(sources, expected, "{fields}");
    }
}

#[test]
fn changing_a_sibling_preserves_only_the_untouched_literal_field() {
    let input = include_str!("../../../../quench-bench/primitives/cd/vector_literal.lua");
    for (write, folded) in [
        ("v.last_idx = n", true),
        ("local a=v a.last_idx=n", true),
        ("v.first_idx = n", false),
        ("local a=v a.first_idx=n", false),
        ("v[arg[1]] = n", false),
    ] {
        let source = input.replace("v.last_idx = n", write);
        let bodies = project(&source);
        let constants = super::effects(bodies[0].as_ref().unwrap())
            .any(|effect| matches!(effect, Effect::Constant(v) if v == Value::number(1.0)));
        assert_eq!(constants, folded, "{write}");
    }
}
