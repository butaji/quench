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

#[test]
fn closed_motion_provisions_every_dispatch_version_and_preserves_calls() {
    use quench_runtime::staged::{Operation, closed_world, program_set::ProgramSet};

    let source = include_bytes!("../../../../quench-bench/lua/awfy/nbody.lua");
    let program = super::compiler::compile_chunk(source, "motion.lua").unwrap();
    let set = ProgramSet::new(vec![&program]).unwrap();
    let stage = closed_world::Stage::bare_host(&super::LuaHost::new("motion.lua", Vec::new()), "_G");
    let world = closed_world::solve(stage, &set, &[0]).unwrap();
    let mut versions = std::collections::HashSet::new();
    let mut transfers = 0;
    let mut held_fields = std::collections::HashSet::new();
    for index in 0..world.summary_count() as u32 {
        let Some(source) = world.proven(|p| p.source_of(index)) else { continue };
        for (pc, instruction) in set.instructions(source).into_iter().enumerate() {
            let Some(row) = world.row(index, pc) else { continue };
            let held = world.proven(|p| p.static_result(&set, index, pc, instruction)).unwrap();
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
            let op = Operation::<(), ()>::decode_projected(instruction, set.context(source), (|| (), ()), false);
            if let Some(op @ (Operation::LoadName { .. } | Operation::Allocate {
                allocation: quench_runtime::staged::Allocation::Closure { .. }, ..
            })) = op {
                assert!(matches!(op.transferred(held.as_ref()), Operation::Nop));
                transfers += 1;
            }
        }
    }
    assert!(transfers > 0);
    assert!(versions.len() >= 2);
    assert!(versions.is_subset(&held_fields));
}
