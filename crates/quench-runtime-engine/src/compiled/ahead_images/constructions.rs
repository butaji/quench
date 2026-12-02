//! The constructions an ahead lane body keeps as their field values (`lane_region::virtual_objects`):
//! a `new F(..)` the closed world proves constructs `F` (`AotFacts::construct_target`), where `F`'s
//! body only stores its parameters and immediate constants into `this` (`initializer_stores`). The
//! plan is the one the VM's construct plan of `F`'s closure makes of the same stores
//! (`dispatch_fast::scalar_construct_plan`): its fields in store order, each a parameter as passed
//! or a constant. The code guards the callee by the image's symbol of `F`'s closure
//! (`HeapValueRecipe::ClosureOf`) and asks the VM whether that closure's plan holds where the
//! construction runs (`LaneHelper::ConstructPlanHolds`), so a closure whose plan the VM has not
//! made yet, or another closure, only leaves to the base body, whose construction makes it.
#[allow(unused_imports)]
use crate::ext_traits::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn named(program: &ResidualProgram, name: &str) -> u32 {
        let is = |id: usize| {
            quench_runtime::test_support::with_record(program, id, |function| {
                function
                    .name
                    .is_some_and(|atom| &program.atoms[atom as usize] == name)
            })
        };
        (0..program.function_count())
            .find(|&id| is(id))
            .expect("a function with that name") as u32
    }

    #[test]
    fn an_initializer_of_parameters_and_immediates_is_kept_by_the_image() {
        let program = quench_runtime::Engine::specialize(
            "function P(x, y) { this.x = x; this.y = y; this.z = 0; } new P(1, 2);",
            "plan.js",
        )
        .unwrap();
        let mut symbols = SymbolTable::new(&program);
        let plan = image_plan(&program, named(&program, "P"), &mut symbols).expect("a plan");
        assert!(matches!(plan.callee, PlanCallee::Image(_)));
        let fields: Vec<ScalarField> = plan.fields.iter().map(|(_, field)| *field).collect();
        assert_eq!(
            fields,
            [
                ScalarField::Parameter(0),
                ScalarField::Parameter(1),
                ScalarField::Constant(quench_runtime::Value::number(0.0))
            ]
        );
    }

    #[test]
    fn a_string_store_keeps_no_plan() {
        let program = quench_runtime::Engine::specialize(
            "function S(x) { this.x = x; this.s = \"a\"; } new S(1);",
            "plan.js",
        )
        .unwrap();
        let mut symbols = SymbolTable::new(&program);
        assert!(image_plan(&program, named(&program, "S"), &mut symbols).is_none());
    }
}
