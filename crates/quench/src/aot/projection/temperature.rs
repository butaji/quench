//! How often each function of the image runs, decided from the solve alone. A body that runs once is compiled at the
//! cheap level (`Temperature::Once`, its own ISA), so the image's compile time goes to the code that runs in loops,
//! which is compiled at the full level. The solver proves it per body (`Proofs::frequency`, over `Abstract::runs_once`):
//! the entry body or a body only called from the entry's allocation prefix, holding no loop. Every other body is hot.
//! This is the one place the decision is made; `module::define` takes the temperature from it, and the object compiles
//! and lays out its bodies by that same `Temperature` (`native_object`).
use quench_layers::engine::Temperature;
use quench_runtime::staged::proofs::{Frequency, Proofs};

/// The temperature of body `index`, as the solve's sealed facts prove it.
pub(super) fn of(proofs: &Proofs<'_>, index: u32) -> Temperature {
    match proofs.frequency(index) {
        Frequency::Once => Temperature::Once,
        Frequency::Hot => Temperature::Hot,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quench_runtime::Engine;
    use quench_runtime::ResidualProgram;
    use quench_runtime::staged::program_set::ProgramSet;
    use std::collections::HashMap;

    fn name_of(program: &ResidualProgram, index: usize) -> Option<String> {
        let function = program.function(index);
        function
            .name
            .or(function.inferred_name)
            .and_then(|atom| program.atoms.get(atom as usize))
            .map(ToString::to_string)
    }

    /// The entry body's temperature, and each named function's, as the projection's solve proves them of `source`.
    fn temperatures(source: &str) -> (Temperature, HashMap<String, Temperature>) {
        let program = Engine::specialize_module(source, "temperature.mjs")
            .map_err(|diagnostics| diagnostics.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))
            .expect("the source compiles");
        let set = ProgramSet::new(vec![&program]).expect("one file has one key rule");
        let mut stage = super::super::node_realm("temperature.mjs");
        let solved = super::super::module::solve(&mut stage, &set, &[0]);
        let plans = quench_runtime::staged::lifetime::plans(Some(&set), &stage, &solved, &|_: u32, _: u32| false);
        let proofs = Proofs::of(&stage, &solved, &plans);
        let named = (0..program.function_count())
            .filter_map(|index| Some((name_of(&program, index)?, of(&proofs, index as u32))))
            .collect();
        (of(&proofs, 0), named)
    }

    #[test]
    fn a_body_called_before_any_loop_runs_once() {
        let (entry, named) = temperatures("function cold(n) { return n * 2; }\nexport const first = cold(1);\n");
        assert_eq!(entry, Temperature::Once);
        assert_eq!(named["cold"], Temperature::Once);
    }

    #[test]
    fn a_body_called_in_a_loop_is_hot() {
        let (entry, named) = temperatures(
            "function hot(n) { return n + 1; }\nlet total = 0;\nfor (let i = 0; i < 10; i++) total = hot(total);\nexport { total };\n",
        );
        assert_eq!(entry, Temperature::Hot);
        assert_eq!(named["hot"], Temperature::Hot);
    }
}
