use super::*;
use crate::compiled::lane_unit::{self, CallTarget, CalleeBinding};

fn unit(source: &str) -> (ResidualProgram, Unit) {
    let program = quench_runtime::Engine::specialize(source, "static-loop.js").unwrap();
    let caller = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == "pipe")
        })
        .unwrap();
    let callee = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == "step")
        })
        .unwrap();
    let body = program.function(caller);
    let unit = lane_unit::unit(
        &program,
        caller as u32,
        body,
        &|owner, pc| {
            (owner == caller as u32
                && body
                    .instructions()
                    .nth(pc as usize)
                    .is_some_and(|op| Operation::<u64, ()>::is_plain_call(op)))
            .then_some(CallTarget {
                function: callee as u32,
                callee: CalleeBinding::Function,
            })
            .into_iter()
            .collect()
        },
        &|id| program.function_get(id as usize),
    )
    .unwrap();
    assert_eq!(unit.frames.len(), 1);
    (program, unit)
}

#[test]
fn one_trip_inline_loop_erases_its_static_test_and_backedge() {
    let (program, unit) = unit(
        "function pipe(x,n){function step(count,value){count=count|0;for(let i=0;i<count;i=(i+1)|0)value=(value^(value<<3))|0;return value;}for(let k=0;k<n;k=(k+1)|0)x=step(1,x);return x;}",
    );
    let residual = specialize(&program, &unit, 0).expect("the constant argument fixes one trip");
    assert_eq!(
        residual.len(),
        unit.instructions.len(),
        "source PC mapping stays unchanged"
    );
    let changed: Vec<_> = residual
        .iter()
        .zip(&unit.instructions)
        .enumerate()
        .filter(|(_, (after, before))| after.imm() != before.imm())
        .collect();
    assert_eq!(changed.len(), 2);
    assert!(Operation::<u64, ()>::is_nop(*changed[0].1.0));
    let (pc, (after, before)) = changed[1];
    assert!(matches!(
        Operation::<u64, ()>::of(*after),
        Some(Operation::Jump)
    ));
    assert!((before.jump_target() as usize) < pc && after.jump_target() as usize > pc);
    assert!(matches!(
        unit.origins[pc],
        lane_unit::Origin::Inlined { .. }
    ));
}

#[test]
fn changing_or_dynamic_trip_counts_keep_their_backedge() {
    for argument in ["2", "count"] {
        let source = format!(
            "function pipe(x,n,count){{function step(count,value){{for(let i=0;i<count;i=(i+1)|0)value=(value+1)|0;return value;}}for(let k=0;k<n;k=(k+1)|0)x=step({argument},x);return x;}}"
        );
        let (program, unit) = unit(&source);
        assert!(
            specialize(&program, &unit, 0).is_none(),
            "{argument} is not one static trip"
        );
    }
    let (program, unit) = unit(
        "function pipe(x,n){function step(count,value){for(let i=0;i<count;i=(i+1)|0)value=(value+1)|0;return value;}let count=1;for(let k=0;k<n;k=(k+1)|0){x=step(count,x);count=2;}return x;}",
    );
    assert!(
        specialize(&program, &unit, 0).is_none(),
        "an enclosing backedge changes the argument"
    );
}

#[test]
fn static_number_boundaries_use_shared_semantics() {
    for (bound, one_trip) in [
        ("0.5", true),
        ("1", true),
        ("1.5", false),
        ("-0", false),
        ("0/0", false),
        ("1/0", false),
        ("-1", false),
        ("2147483648", false),
        ("4294967297|0", true),
    ] {
        let source = format!(
            "function pipe(x,n){{function step(count,value){{for(let i=0;i<count;i=(i+1)|0)value=(value+1)|0;return value;}}for(let k=0;k<n;k=(k+1)|0)x=step({bound},x);return x;}}"
        );
        let (program, unit) = unit(&source);
        assert_eq!(
            specialize(&program, &unit, 0).is_some(),
            one_trip,
            "bound {bound}\n{}",
            program.disassemble()
        );
    }
}

#[test]
fn polymorphic_call_results_join_before_proving_control() {
    let program = quench_runtime::Engine::specialize("function one(){return 1;}function two(){return 2;}function pipe(fn){let count=fn();let value=0;for(let i=0;i<count;i=(i+1)|0)value=(value+1)|0;return value;}", "static-alternatives.js").unwrap();
    let body = program.function(3);
    let unit = lane_unit::unit(
        &program,
        3,
        body,
        &|owner, pc| {
            if owner == 3
                && body
                    .instructions()
                    .nth(pc as usize)
                    .is_some_and(|op| Operation::<u64, ()>::is_plain_call(op))
            {
                [1, 2]
                    .map(|function| CallTarget {
                        function,
                        callee: CalleeBinding::Function,
                    })
                    .to_vec()
            } else {
                Vec::new()
            }
        },
        &|id| program.function_get(id as usize),
    )
    .unwrap();
    assert_eq!(unit.frames.len(), 2);
    assert_eq!(unit.frames[0].alternative, Some(unit.markers[1]));
    assert!(
        specialize(&program, &unit, 0).is_none(),
        "both admitted call results contribute to the bound"
    );
}
