//! A changing field may be an arithmetic input, never evidence that the
//! next iteration takes the same control path.
use super::{Effect, project};
use quench_runtime::Value;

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
