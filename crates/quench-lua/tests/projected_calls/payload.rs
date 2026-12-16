//! A private record can carry one varying field through its original register.
use super::{Effect, project};

fn scalar_payload(args: &str, extra: &str) -> bool {
    let bodies = project(&format!(
        "local function make(x,y,z) local p={{x=x,y=y,z=z}} return p end
         for i=1,100 do
            local p=make({args})
            {extra}
            print(p.x ~ p.y ~ p.z)
         end"
    ));
    let body = bodies[1].as_ref().unwrap();
    matches!(body.before[0].as_ref().unwrap().effect, Some(Effect::Alias(_)))
}

#[test]
fn payload_may_move_among_constant_fields() {
    for args in ["i,4,0", "4,i,0", "4,0,i"] {
        assert!(scalar_payload(args, ""), "{args}");
    }
}

#[test]
fn payload_requires_one_word_and_no_other_observers() {
    assert!(!scalar_payload("i,i+1,0", ""));
    assert!(!scalar_payload("i,4,0", "local q=p q.y=i"));
    assert!(!scalar_payload("i,4,0", "print(p == make(i,4,0))"));
}

#[test]
fn numeric_constructor_edges_preserve_product_bounds() {
    let bodies = project(
        "local function make(x,y,z) local p={x=x,y=y,z=z} return p end
         local function dot(a,b) return a.x*b.x+a.y*b.y+a.z*b.z end
         local axis=make(1,2,3)
         local n=arg[1] and 2000000 or 0
         local total=0
         for i=1,n do
             local p=make(i,4,0)
             total=total ~ dot(p,axis)
         end
         print(total)"
    );
    let constructors = bodies.iter().flatten().filter(|body| body.source == 1);
    assert_eq!(constructors.count(), 2);
    let dot = bodies[2].as_ref().unwrap();
    let bounds = dot.returned.ty.int_range().expect("a bounded integer product");
    assert!(bounds.min >= 8 && bounds.min <= 9);
    assert_eq!(bounds.max, 2_000_008);
}

fn arithmetic_effect(expression: &str, inputs: &str) -> Option<Effect> {
    let bodies = project(&format!(
        "local function f(x,y) return {expression} end
         local n=arg[1] and 29 or 7
         print((f({inputs})))"
    ));
    bodies[1].as_ref()?.before[0].as_ref()?.effect
}

#[test]
fn integer_identities_keep_the_varying_operand() {
    for (expression, inputs, source) in [
        ("x*y", "n,1", 0), ("x*y", "1,n", 1),
        ("x+y", "n,0", 0), ("x+y", "0,n", 1),
        ("x-y", "n,0", 0),
    ] {
        let effect = arithmetic_effect(expression, inputs);
        assert!(matches!(effect, Some(Effect::Alias(reg)) if reg.index() == source),
            "{expression} with {inputs} produced {effect:?}");
    }
}

#[test]
fn only_exact_integer_results_discharge_arithmetic() {
    for (inputs, expected) in [("4,2", 8), ("n,0", 0)] {
        let effect = arithmetic_effect("x*y", inputs);
        assert!(matches!(effect, Some(Effect::Constant(v)) if v.as_int() == Some(expected)),
            "{inputs} produced {effect:?}");
    }
    for (expression, inputs) in [
        ("x-y", "0,n"), ("x*y", "n,2"), ("x*y", "n,1.5"),
        ("x*y", "2147483647,2"), ("x/y", "n,1"),
    ] {
        let effect = arithmetic_effect(expression, inputs);
        assert!(!matches!(effect, Some(Effect::Constant(_) | Effect::Alias(_))),
            "{expression} with {inputs} produced {effect:?}");
    }
}

#[test]
fn storage_factories_keep_initial_and_growth_allocations_distinct() {
    let bodies = project(
        "local function alloc(n) local t={} t.n=n return t end
         local function init(holder)
             holder.data=alloc(10)
             holder.more=alloc(20)
         end
         local a,b,c,d,e,f,g,h={},{},{},{},{},{},{},{}
         init(a) init(b) init(c) init(d) init(e) init(f) init(g) init(h)
         a.data[1]=arg[1] ~= nil
         h.more[1]={x=13}
         if a.data[1] then print(h.more[1].x) else print(3) end"
    );
    let factories = bodies.iter().flatten().filter(|body| body.source == 1);
    let sites = factories.map(|body| body.returned.value.points).collect::<Vec<_>>();
    assert_eq!(sites.len(), 16);
    for (i, site) in sites.iter().enumerate() {
        assert!(!sites[..i].contains(site));
    }
}

#[test]
fn excess_origins_join_the_general_summary() {
    let bodies = project(
        "local function alloc(x) local t={} t.x=x return t end
         local a,b,c=alloc(1),alloc(2),alloc(3)
         local d,e,f=alloc(4),alloc(5),alloc(6)
         local g,h,i=alloc(7),alloc(8),alloc(9)
         print(a.x+i.x)"
    );
    assert_eq!(bodies.iter().flatten().filter(|body| body.source == 1).count(), 8);
    let general = bodies[1].as_ref().unwrap();
    let range = general.entries[0].as_ref().unwrap().slots[0].ty.int_range().unwrap();
    assert!(range.min <= 1 && range.max >= 9);
}

#[test]
fn marker_calls_retain_the_receivers_key_method() {
    let bodies = project(
        "local A,B={},{}
         function A:read() return self.x end
         function B:read() return self.y end
         local function put(t,k,v) t.value=v return k:read() end
         local t,u={},{}
         local a=setmetatable({x=13},{__index=A})
         local b=setmetatable({y=7},{__index=B})
         print((put(t,a,true)))
         print((put(u,b,true)))
         print((put(t,a,false)))"
    );
    let mut targets = bodies.iter().flatten()
        .filter(|body| body.source == 3)
        .flat_map(super::effects)
        .filter_map(|effect| match effect {
            Effect::Direct(target) => Some(bodies[target as usize].as_ref().unwrap().source),
            _ => None,
        })
        .collect::<Vec<_>>();
    targets.sort_unstable();
    assert_eq!(targets, [1, 2]);
}

#[test]
fn optional_boolean_allows_only_branches_and_dead_results() {
    use super::{Type, ValueType};
    let boolean = Type::language(ValueType::Boolean);
    for (observer, reduced) in [
        ("if get(p) then print(7) else print(3) end", true),
        ("if not get(p) then print(3) end", true),
        ("get(p) print(7)", true),
        ("get(p) if get(p) then print(7) end", true),
        ("get(p) print(get(p)==nil)", false),
        ("if get(p)==nil then print(3) end", false),
        ("local r=get(p) if r then print(7) else print(r==nil) end", false),
        ("if get(p) then print(7) end print((get(p)))", false),
        ("return get(p)", false),
    ] {
        let bodies = project(&format!(
            "local function get(p) if p then return true end return nil end
             local p=arg[1] ~= nil
             {observer}"
        ));
        let get = bodies.iter().flatten().find(|body| body.source == 1).unwrap();
        assert_eq!(get.returned.ty == boolean, reduced, "{observer}");
    }
}

#[test]
fn a_boolean_field_selects_only_compatible_receivers() {
    use super::{Type, ValueType};
    let boolean = Type::language(ValueType::Boolean);
    for (mutation, narrowed) in [
        ("", true),
        ("local alias=r alias.fresh=false", false),
        ("r.fresh=arg[2] ~= nil", false),
        ("r.old=nil", false),
    ] {
        let bodies = project(&format!(
            "local function choose(p)
                 if p then return {{fresh=true,old=nil}} end
                 return {{fresh=false,old=false}}
             end
             local function read(p)
                 local r=choose(p)
                 {mutation}
                 if not r.fresh then return r.old end
                 return true
             end
             print((read(arg[1] ~= nil)))"
        ));
        let read = bodies.iter().flatten().find(|body| body.source == 2).unwrap();
        assert_eq!(read.returned.ty == boolean, narrowed, "{mutation}");
    }
}
