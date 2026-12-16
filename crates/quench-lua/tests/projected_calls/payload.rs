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
